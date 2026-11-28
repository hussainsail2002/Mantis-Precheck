//! Background thread: loads CAD files and runs the planner so the window
//! stays responsive. Only the newest planning request is processed.

use eframe::egui;
use mantis_core::{plan_print, Mesh, PrintPlan, PrintSettings};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::sync::Arc;

pub enum Job {
    Load(PathBuf),
    LoadBytes { name: String, bytes: Vec<u8> },
    Plan { mesh: Arc<Mesh>, settings: PrintSettings, generation: u64 },
}

pub enum Msg {
    Loaded { name: String, path: Option<PathBuf>, mesh: Arc<Mesh>, seconds: f32 },
    LoadFailed(String),
    Planned { generation: u64, plan: Box<PrintPlan>, seconds: f32 },
}

pub struct Worker {
    tx: Sender<Job>,
    pub rx: Receiver<Msg>,
}

impl Worker {
    pub fn start(ctx: egui::Context) -> Self {
        let (tx, job_rx) = channel::<Job>();
        let (msg_tx, rx) = channel::<Msg>();
        std::thread::Builder::new()
            .name("mantis-worker".into())
            .spawn(move || run(job_rx, msg_tx, ctx))
            .expect("could not start worker thread");
        Self { tx, rx }
    }
    pub fn send(&self, job: Job) {
        let _ = self.tx.send(job);
    }
}

fn run(rx: Receiver<Job>, tx: Sender<Msg>, ctx: egui::Context) {
    while let Ok(mut job) = rx.recv() {
        // Skip stale plan requests: keep only the newest one in the queue.
        loop {
            match rx.try_recv() {
                Ok(next) => {
                    if matches!(job, Job::Load(_) | Job::LoadBytes { .. }) && matches!(next, Job::Plan { .. }) {
                        // Never drop a load; process it, then continue.
                        handle(job, &tx);
                        ctx.request_repaint();
                    }
                    job = next;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return,
            }
        }
        handle(job, &tx);
        ctx.request_repaint();
    }
}

fn handle(job: Job, tx: &Sender<Msg>) {
    let t0 = std::time::Instant::now();
    match job {
        Job::Load(path) => {
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            match Mesh::load(&path) {
                Ok(mut m) => {
                    m.drop_to_bed();
                    let _ = tx.send(Msg::Loaded { name, path: Some(path), mesh: Arc::new(m), seconds: t0.elapsed().as_secs_f32() });
                }
                Err(e) => {
                    let _ = tx.send(Msg::LoadFailed(format!("{name}: {e}")));
                }
            }
        }
        Job::LoadBytes { name, bytes } => {
            let r = if name.to_lowercase().ends_with(".stl") {
                Mesh::from_stl_bytes(&bytes)
            } else {
                String::from_utf8(bytes)
                    .map_err(|_| mantis_core::mesh::MeshError::Parse("not a text STEP file".into()))
                    .and_then(|t| mantis_core::step::load_step_str(&t, None))
            };
            match r {
                Ok(mut m) => {
                    m.drop_to_bed();
                    let _ = tx.send(Msg::Loaded { name, path: None, mesh: Arc::new(m), seconds: t0.elapsed().as_secs_f32() });
                }
                Err(e) => {
                    let _ = tx.send(Msg::LoadFailed(format!("{name}: {e}")));
                }
            }
        }
        Job::Plan { mesh, settings, generation } => {
            let plan = plan_print(&mesh, &settings);
            let _ = tx.send(Msg::Planned { generation, plan: Box::new(plan), seconds: t0.elapsed().as_secs_f32() });
        }
    }
}
