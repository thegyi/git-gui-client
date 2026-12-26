//! GitLab CI: pipelines, jobs and incremental job logs (read-only).

use crate::gitlab::{self, GitlabFileConfig};
use git2::Repository;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::io::{self, Read};
use std::time::Duration;

const PER_PAGE: usize = 100;
const MAX_JOB_PAGES: usize = 10;
/// Largest piece of a log handed to the UI at once; older output is skipped.
const MAX_LOG_CHUNK: usize = 1024 * 1024;

#[derive(Deserialize, Serialize)]
#[serde(rename_all(serialize = "camelCase", deserialize = "snake_case"))]
pub struct Pipeline {
    pub id: u64,
    pub status: String,
    pub source: Option<String>,
    pub r#ref: Option<String>,
    pub sha: String,
    pub web_url: String,
    pub created_at: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all(serialize = "camelCase", deserialize = "snake_case"))]
pub struct DownstreamPipeline {
    pub web_url: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all(serialize = "camelCase", deserialize = "snake_case"))]
pub struct Job {
    pub id: u64,
    pub name: String,
    pub stage: String,
    pub status: String,
    #[serde(default)]
    pub allow_failure: bool,
    pub duration: Option<f64>,
    pub failure_reason: Option<String>,
    pub web_url: Option<String>,
    /// Trigger jobs start another pipeline and have no log of their own.
    #[serde(default)]
    pub is_trigger: bool,
    pub downstream_pipeline: Option<DownstreamPipeline>,
}

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct JobLogChunk {
    pub content: String,
    /// Offset to pass to the next call.
    pub next_offset: u64,
    /// The log is now shorter than the requested offset: start over from 0.
    pub reset: bool,
    /// Output between the requested offset and `content` was left out.
    pub skipped: bool,
}

/// A GitLab project reachable with the stored token.
pub struct Client {
    project_url: String,
    token: String,
    agent: ureq::Agent,
}

impl Client {
    pub fn for_repo(
        app: &tauri::AppHandle,
        repo: &Repository,
        remote: &str,
    ) -> Result<Self, String> {
        let cfg = gitlab::load_file_pub(app);
        let project = project_for_repo(repo, remote, &cfg)
            .ok_or_else(|| "no remote points at the configured GitLab server".to_string())?;
        let token = gitlab::token_for_test(None)
            .ok_or_else(|| "GitLab API token is not configured; add one in Settings".to_string())?;
        Ok(Self::new(&cfg.url, &project, token))
    }

    fn new(base_url: &str, project: &str, token: String) -> Self {
        Self {
            project_url: format!(
                "{}/api/v4/projects/{}",
                gitlab::normalize_url(base_url),
                gitlab::path_encode(project)
            ),
            token,
            agent: ureq::AgentBuilder::new()
                .timeout_connect(Duration::from_secs(10))
                .timeout_read(Duration::from_secs(30))
                .build(),
        }
    }

    fn get(&self, path: &str) -> Result<ureq::Response, String> {
        self.agent
            .get(&format!("{}/{path}", self.project_url))
            .set("PRIVATE-TOKEN", &self.token)
            .call()
            .map_err(|error| match error {
                ureq::Error::Status(401, _) => {
                    "GitLab rejected the API token (401); check it in Settings".to_string()
                }
                ureq::Error::Status(403, _) => {
                    "GitLab denied access (403); the token needs the read_api scope and access to this project's CI/CD".to_string()
                }
                ureq::Error::Status(404, _) => {
                    "GitLab project or CI resource not found (404), or the token cannot access it".to_string()
                }
                other => format!("GitLab request failed: {other}"),
            })
    }

    fn get_json<T: DeserializeOwned>(&self, path: &str) -> Result<T, String> {
        serde_json::from_reader(self.get(path)?.into_reader())
            .map_err(|e| format!("unexpected GitLab response: {e}"))
    }

    pub fn pipelines(&self, limit: u32) -> Result<Vec<Pipeline>, String> {
        let limit = limit.clamp(1, PER_PAGE as u32);
        self.get_json(&format!("pipelines?per_page={limit}"))
    }

    /// All current jobs of a pipeline, including trigger jobs, in creation
    /// order (which is also stage order).
    pub fn jobs(&self, pipeline_id: u64) -> Result<Vec<Job>, String> {
        let mut jobs = self.all_pages(&format!("pipelines/{pipeline_id}/jobs"))?;
        let mut triggers = self.all_pages(&format!("pipelines/{pipeline_id}/bridges"))?;
        for trigger in &mut triggers {
            trigger.is_trigger = true;
        }
        jobs.append(&mut triggers);
        jobs.sort_by_key(|job| job.id);
        Ok(jobs)
    }

    fn all_pages(&self, path: &str) -> Result<Vec<Job>, String> {
        let mut all = Vec::new();
        for page in 1..=MAX_JOB_PAGES {
            let mut jobs: Vec<Job> =
                self.get_json(&format!("{path}?per_page={PER_PAGE}&page={page}"))?;
            let last = jobs.len() < PER_PAGE;
            all.append(&mut jobs);
            if last {
                break;
            }
        }
        Ok(all)
    }

    /// Log output after byte `offset`. GitLab always sends the whole log, so
    /// the part already shown is discarded here instead of in the UI.
    pub fn job_log(&self, job_id: u64, offset: u64) -> Result<JobLogChunk, String> {
        let reader = self.get(&format!("jobs/{job_id}/trace"))?.into_reader();
        read_log_chunk(reader, offset, MAX_LOG_CHUNK)
            .map_err(|e| format!("could not read job log: {e}"))
    }
}

/// Path of the GitLab project behind `preferred` remote, or else behind the
/// first remote that points at the configured server.
fn project_for_repo(repo: &Repository, preferred: &str, cfg: &GitlabFileConfig) -> Option<String> {
    let preferred_url = repo
        .find_remote(preferred)
        .ok()
        .and_then(|remote| remote.url().map(str::to_string));
    preferred_url
        .into_iter()
        .chain(gitlab::repo_remote_urls(repo))
        .find_map(|url| gitlab::project_path(&url, &cfg.url))
}

fn read_log_chunk(mut reader: impl Read, offset: u64, max: usize) -> io::Result<JobLogChunk> {
    let already_read = io::copy(&mut reader.by_ref().take(offset), &mut io::sink())?;
    if already_read < offset {
        return Ok(JobLogChunk {
            content: String::new(),
            next_offset: 0,
            reset: true,
            skipped: false,
        });
    }

    let mut bytes = Vec::new();
    let mut total = 0u64;
    let mut skipped = false;
    loop {
        let read = reader.by_ref().take(max as u64).read_to_end(&mut bytes)?;
        total += read as u64;
        if bytes.len() > max {
            bytes.drain(..bytes.len() - max);
            skipped = true;
        }
        if read == 0 {
            break;
        }
    }
    if skipped {
        // Start on a whole line.
        if let Some(newline) = bytes.iter().position(|b| *b == b'\n') {
            bytes.drain(..=newline);
        }
    }
    // A running log can end inside a character; leave it for the next call.
    let incomplete = incomplete_utf8_tail(&bytes);
    bytes.truncate(bytes.len() - incomplete);
    Ok(JobLogChunk {
        content: String::from_utf8_lossy(&bytes).into_owned(),
        next_offset: offset + total - incomplete as u64,
        reset: false,
        skipped,
    })
}

/// Length of an unfinished UTF-8 sequence at the end of `bytes`.
fn incomplete_utf8_tail(bytes: &[u8]) -> usize {
    for (index, byte) in bytes.iter().rev().take(3).enumerate() {
        let have = index + 1;
        let need = match byte {
            0x80..=0xBF => continue,
            0xC0..=0xDF => 2,
            0xE0..=0xEF => 3,
            0xF0..=0xF7 => 4,
            _ => 1,
        };
        return if need > have { have } else { 0 };
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    #[test]
    fn reads_only_new_log_output() {
        let chunk = read_log_chunk(&b"one\ntwo\n"[..], 4, 100).unwrap();
        assert_eq!(chunk.content, "two\n");
        assert_eq!(chunk.next_offset, 8);
        assert!(!chunk.reset && !chunk.skipped);

        let unchanged = read_log_chunk(&b"one\ntwo\n"[..], 8, 100).unwrap();
        assert_eq!(unchanged.content, "");
        assert_eq!(unchanged.next_offset, 8);
    }

    #[test]
    fn restarts_when_the_log_shrinks() {
        let chunk = read_log_chunk(&b"new"[..], 10, 100).unwrap();
        assert!(chunk.reset);
        assert_eq!(chunk.next_offset, 0);
    }

    #[test]
    fn keeps_the_end_of_a_long_log_on_a_line_boundary() {
        let chunk = read_log_chunk(&b"first\nsecond\nthird\n"[..], 0, 9).unwrap();
        assert_eq!(chunk.content, "third\n");
        assert_eq!(chunk.next_offset, 19);
        assert!(chunk.skipped);
    }

    #[test]
    fn does_not_split_multibyte_characters() {
        let log = "ok ű€".as_bytes();
        let first = read_log_chunk(&log[..log.len() - 1], 0, 100).unwrap();
        assert_eq!(first.content, "ok ű");
        let second = read_log_chunk(log, first.next_offset, 100).unwrap();
        assert_eq!(second.content, "€");
        assert_eq!(second.next_offset, log.len() as u64);
    }

    /// Serve one canned response per expected request, checking its path.
    fn serve(responses: Vec<(&'static str, u16, &'static str)>) -> (String, std::thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let handle = std::thread::spawn(move || {
            for (path, status, body) in responses {
                let (mut stream, _) = listener.accept().unwrap();
                let lines: Vec<String> = BufReader::new(stream.try_clone().unwrap())
                    .lines()
                    .map(|line| line.unwrap())
                    .take_while(|line| !line.is_empty())
                    .collect();
                assert_eq!(lines[0], format!("GET {path} HTTP/1.1"));
                assert!(lines.iter().any(|l| l.eq_ignore_ascii_case("private-token: secret")));
                write!(
                    stream,
                    "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        (url, handle)
    }

    #[test]
    fn merges_jobs_and_triggers_in_creation_order() {
        let (url, server) = serve(vec![
            (
                "/api/v4/projects/team%2Fapp/pipelines/7/jobs?per_page=100&page=1",
                200,
                r#"[{"id":12,"name":"test","stage":"test","status":"running","web_url":"u"},
                    {"id":10,"name":"build","stage":"build","status":"success","duration":1.5}]"#,
            ),
            (
                "/api/v4/projects/team%2Fapp/pipelines/7/bridges?per_page=100&page=1",
                200,
                r#"[{"id":11,"name":"deps","stage":"build","status":"success",
                     "downstream_pipeline":{"id":9,"web_url":"d"}}]"#,
            ),
        ]);
        let jobs = Client::new(&url, "team/app", "secret".into()).jobs(7).unwrap();
        server.join().unwrap();
        let summary: Vec<_> = jobs.iter().map(|j| (j.id, j.is_trigger)).collect();
        assert_eq!(summary, [(10, false), (11, true), (12, false)]);
    }

    #[test]
    fn explains_a_rejected_token() {
        let (url, server) = serve(vec![(
            "/api/v4/projects/team%2Fapp/pipelines?per_page=30",
            401,
            "{}",
        )]);
        let error = Client::new(&url, "team/app", "secret".into())
            .pipelines(30)
            .err()
            .unwrap();
        server.join().unwrap();
        assert!(error.contains("token"));
        assert!(!error.contains("secret"));
    }
}
