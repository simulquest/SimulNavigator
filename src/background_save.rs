//! Écritures atomiques regroupées, sérialisation et fsync hors du thread graphique.
use crate::storage;
use serde::Serialize;
use std::{
    collections::HashMap,
    io,
    path::PathBuf,
    sync::{Arc, Condvar, Mutex},
    thread::JoinHandle,
    time::{Duration, Instant},
};

type WriteJob = Box<dyn FnOnce() -> io::Result<()> + Send>;
struct Pending {
    job: WriteJob,
    first: Instant,
    due: Instant,
}
#[derive(Default)]
struct State {
    pending: HashMap<PathBuf, Pending>,
    errors: HashMap<PathBuf, String>,
    closing: bool,
}
#[derive(Clone)]
pub struct Sender(Arc<(Mutex<State>, Condvar)>);
pub struct Writer {
    sender: Sender,
    thread: Option<JoinHandle<()>>,
}

impl Writer {
    pub fn new(report: impl Fn(PathBuf, Result<(), String>) + Send + 'static) -> io::Result<Self> {
        let sender = Sender(Arc::new((Mutex::new(State::default()), Condvar::new())));
        let shared = sender.0.clone();
        let thread = std::thread::Builder::new()
            .name("simulnavigator-save".into())
            .spawn(move || {
                let (lock, wake) = &*shared;
                loop {
                    let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
                    while state.pending.is_empty() && !state.closing {
                        state = wake.wait(state).unwrap_or_else(|e| e.into_inner());
                    }
                    if state.pending.is_empty() && state.closing {
                        break;
                    }
                    let now = Instant::now();
                    let due = state.pending.values().map(|p| p.due).min().unwrap();
                    if !state.closing && due > now {
                        drop(
                            wake.wait_timeout(state, due - now)
                                .unwrap_or_else(|e| e.into_inner()),
                        );
                        continue;
                    }
                    let paths: Vec<_> = state
                        .pending
                        .iter()
                        .filter(|(_, p)| state.closing || p.due <= now)
                        .map(|(path, _)| path.clone())
                        .collect();
                    let jobs: Vec<_> = paths
                        .into_iter()
                        .map(|path| {
                            let job = state.pending.remove(&path).unwrap().job;
                            (path, job)
                        })
                        .collect();
                    drop(state);
                    for (path, job) in jobs {
                        let result = job().map_err(|e| e.to_string());
                        let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
                        if let Err(error) = &result {
                            state.errors.insert(path.clone(), error.clone());
                        } else {
                            state.errors.remove(&path);
                        }
                        drop(state);
                        report(path, result);
                    }
                }
            })?;
        Ok(Self {
            sender,
            thread: Some(thread),
        })
    }
    pub fn sender(&self) -> Sender {
        self.sender.clone()
    }
    pub fn finish(&mut self) -> io::Result<()> {
        let (lock, wake) = &*self.sender.0;
        lock.lock().unwrap_or_else(|e| e.into_inner()).closing = true;
        wake.notify_one();
        if let Some(thread) = self.thread.take() {
            thread
                .join()
                .map_err(|_| io::Error::other("Worker de sauvegarde interrompu."))?;
        }
        let state = lock.lock().unwrap_or_else(|e| e.into_inner());
        if !state.errors.is_empty() {
            return Err(io::Error::other(
                state
                    .errors
                    .iter()
                    .map(|(path, error)| {
                        format!(
                            "{} : {error}",
                            path.file_name().unwrap_or_default().to_string_lossy()
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n"),
            ));
        }
        Ok(())
    }
}
impl Drop for Writer {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}
impl Sender {
    pub fn save<T: Serialize + Send + 'static>(
        &self,
        path: &std::path::Path,
        value: T,
    ) -> io::Result<()> {
        let (lock, wake) = &*self.0;
        let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
        if state.closing {
            return Err(io::Error::other("Sauvegarde déjà fermée."));
        }
        let now = Instant::now();
        let first = state.pending.get(path).map(|p| p.first).unwrap_or(now);
        let destination = path.to_owned();
        state.pending.insert(
            path.to_owned(),
            Pending {
                job: Box::new(move || storage::write_json(&destination, &value)),
                first,
                due: (now + Duration::from_millis(400)).min(first + Duration::from_secs(2)),
            },
        );
        drop(state);
        wake.notify_one();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    fn directory() -> PathBuf {
        let path = PathBuf::from(r"C:\Windows\Temp\opencode").join(format!(
            "mini-nav-save-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&path).unwrap();
        path
    }

    #[test]
    fn closing_flushes_latest_values_for_each_file_and_rejects_late_saves() {
        let directory = directory();
        let first = directory.join("first.json");
        let second = directory.join("second.json");
        let (reports, received) = mpsc::channel();
        let mut writer = Writer::new(move |path, result| {
            reports.send((path, result)).unwrap();
        })
        .unwrap();
        let sender = writer.sender();
        sender.save(&first, 1).unwrap();
        // Garantir le regroupement même sur une machine fortement chargée.
        {
            let mut state = sender.0.0.lock().unwrap();
            state.pending.get_mut(&first).unwrap().due = Instant::now() + Duration::from_secs(60);
        }
        sender.save(&first, 2).unwrap();
        sender.save(&second, vec!["été", "final"]).unwrap();
        writer.finish().unwrap();
        assert_eq!(storage::read_json::<i32>(&first).unwrap(), Some(2));
        assert_eq!(
            storage::read_json::<Vec<String>>(&second).unwrap(),
            Some(vec!["été".into(), "final".into()])
        );
        let reports: Vec<_> = received.try_iter().collect();
        assert_eq!(reports.len(), 2);
        assert!(reports.iter().all(|(_, result)| result.is_ok()));
        assert!(sender.save(&first, 3).is_err());
        writer.finish().unwrap();
        std::fs::remove_file(first).unwrap();
        std::fs::remove_file(second).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn write_errors_are_reported_and_returned_at_shutdown() {
        let directory = directory();
        let destination = directory.join("blocked.json");
        std::fs::create_dir(&destination).unwrap();
        let (reports, received) = mpsc::channel();
        let mut writer = Writer::new(move |path, result| {
            reports.send((path, result)).unwrap();
        })
        .unwrap();
        writer.sender().save(&destination, true).unwrap();
        let error = writer.finish().unwrap_err();
        assert!(error.to_string().contains("blocked.json"));
        let (path, result) = received.try_recv().unwrap();
        assert_eq!(path, destination);
        assert!(result.is_err());
        assert!(destination.is_dir());
        std::fs::remove_dir(destination).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn a_successful_retry_clears_the_previous_write_error() {
        let directory = directory();
        let destination = directory.join("retry.json");
        std::fs::create_dir(&destination).unwrap();
        let (reports, received) = mpsc::channel();
        let mut writer = Writer::new(move |_, result| {
            reports.send(result).unwrap();
        })
        .unwrap();
        let sender = writer.sender();
        sender.save(&destination, false).unwrap();
        assert!(
            received
                .recv_timeout(Duration::from_secs(10))
                .unwrap()
                .is_err()
        );
        std::fs::remove_dir(&destination).unwrap();
        sender.save(&destination, true).unwrap();
        assert!(
            received
                .recv_timeout(Duration::from_secs(10))
                .unwrap()
                .is_ok()
        );
        writer.finish().unwrap();
        assert_eq!(
            storage::read_json::<bool>(&destination).unwrap(),
            Some(true)
        );
        std::fs::remove_file(destination).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }
}
