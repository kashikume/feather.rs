//! The benchmark run: its script (a warm-up, then each camera in turn), the frames measured
//! and the statistics of the report.

use feather::featherapp::{BindCounts, FrameTimings, GpuTimings};
use serde::Serialize;

/// The demo's clock advances this much per frame during a run, whatever the wall clock does,
/// so that every run renders the same frames.
pub const STEP: f32 = 1.0 / 60.0;
/// Seconds of the demo's clock before measuring starts (the first camera's view).
pub const WARM_UP: f32 = 2.0;
/// Seconds of the demo's clock each camera is measured for.
pub const PER_VIEW: f32 = 10.0;

/// One frame of a run.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sample {
    /// From one update to the next, in seconds (wall clock).
    pub frame: f32,
    /// The engine's time collecting the draws (`FrameStats::collect_time`), in seconds.
    pub collect: f32,
    /// The demo's own update (simulation, placing nodes), in seconds.
    pub update: f32,
    /// The demo scene's draws (nodes drawn), draw calls, nodes culled and shadow draws.
    pub draws: usize,
    pub draw_calls: usize,
    pub culled: usize,
    pub shadow_draws: usize,
    pub shadow_draw_calls: usize,
    /// Triangles in the draws, and in the shadow draws.
    pub triangles: usize,
    pub shadow_triangles: usize,
    /// Nodes whose uniforms were recomputed (`SceneStats::nodes_updated`).
    pub nodes_updated: usize,
    /// What the frame's command buffer bound (`FrameStats::binds`, all scenes).
    pub binds: BindCounts,
    /// Where the frame's CPU time went (`FrameStats::timings`).
    pub timings: FrameTimings,
    /// Where the GPU's time went (`FrameStats::gpu`), in a frame a few before this one.
    pub gpu: Option<GpuTimings>,
}

/// A run in progress: frames counted on the demo's clock, samples per camera.
pub struct Run {
    /// Frames since the run started.
    frame: u32,
    /// The samples of each camera (by its index in the script).
    samples: Vec<Vec<Sample>>,
    views: usize,
}

/// Where a run is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Before measuring, showing the first camera.
    WarmUp,
    /// Measuring camera `n` (an index into the script).
    View(usize),
    /// Done: every camera was measured.
    Finished,
}

impl Run {
    /// A run measuring `views` cameras, one after another.
    pub fn new(views: usize) -> Self {
        Self {
            frame: 0,
            samples: vec![Vec::new(); views],
            views,
        }
    }

    /// The demo's clock now, in seconds since the run started.
    pub fn time(&self) -> f32 {
        self.frame as f32 * STEP
    }

    pub fn phase(&self) -> Phase {
        phase_at(self.time(), self.views)
    }

    /// How much of the run is done, `0.0..=1.0`.
    pub fn progress(&self) -> f32 {
        (self.time() / (WARM_UP + PER_VIEW * self.views as f32)).min(1.0)
    }

    /// Seconds of the demo's clock into the current camera's measurement (or the warm-up).
    pub fn time_in_phase(&self) -> f32 {
        let t = self.time();
        if t < WARM_UP {
            t
        } else {
            (t - WARM_UP) % PER_VIEW
        }
    }

    /// Counts a frame drawn at `time()`; then the clock moves on.
    pub fn next_frame(&mut self) {
        self.frame += 1;
    }

    /// Keeps `sample`, measured while the run showed camera `view`.
    pub fn record(&mut self, view: usize, sample: Sample) {
        if let Some(samples) = self.samples.get_mut(view) {
            samples.push(sample);
        }
    }

    pub fn samples(&self, view: usize) -> &[Sample] {
        &self.samples[view]
    }
}

/// Where a run measuring `views` cameras is at `time` seconds of the demo's clock.
pub fn phase_at(time: f32, views: usize) -> Phase {
    if time < WARM_UP {
        return Phase::WarmUp;
    }
    let view = ((time - WARM_UP) / PER_VIEW) as usize;
    if view < views {
        Phase::View(view)
    } else {
        Phase::Finished
    }
}

/// Frame times in milliseconds: their mean, percentiles and worst.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Times {
    pub mean: f32,
    pub p50: f32,
    pub p95: f32,
    pub p99: f32,
    pub worst: f32,
}

impl Times {
    /// From times in seconds; zeros for none.
    pub fn of(seconds: &[f32]) -> Self {
        if seconds.is_empty() {
            return Self::default();
        }
        let mut ms: Vec<f32> = seconds.iter().map(|s| s * 1000.0).collect();
        ms.sort_by(f32::total_cmp);
        Self {
            mean: ms.iter().sum::<f32>() / ms.len() as f32,
            p50: percentile(&ms, 50.0),
            p95: percentile(&ms, 95.0),
            p99: percentile(&ms, 99.0),
            worst: *ms.last().unwrap(),
        }
    }
}

/// The `p`th percentile of `sorted` (ascending, not empty), by the nearest rank: the smallest
/// value with at least `p` percent of the values at or below it.
pub fn percentile(sorted: &[f32], p: f32) -> f32 {
    let rank = (p / 100.0 * sorted.len() as f32).ceil() as usize;
    sorted[rank.clamp(1, sorted.len()) - 1]
}

/// The measurements of one camera.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct ViewResult {
    pub view: String,
    pub frames: usize,
    /// Frames per second of wall clock.
    pub fps: f32,
    pub frame_ms: Times,
    /// Means per frame, in milliseconds.
    pub collect_ms: f32,
    pub update_ms: f32,
    /// Means per frame.
    pub draws: f32,
    /// Draw calls issued for `draws` (`SceneStats::draw_calls`).
    pub draw_calls: f32,
    pub culled: f32,
    pub shadow_draws: f32,
    /// Draw calls issued for the shadow casters (`SceneStats::shadow_draw_calls`).
    pub shadow_draw_calls: f32,
    /// Triangles drawn in the main pass and into the shadow map (`SceneStats::triangles`,
    /// `shadow_triangles`).
    pub triangles: f64,
    pub shadow_triangles: f64,
    /// Nodes whose uniforms were recomputed (`SceneStats::nodes_updated`).
    pub nodes_updated: f32,
    /// Pipelines, other descriptor sets and mesh buffers bound per frame (means, all scenes).
    pub pipeline_binds: f32,
    pub set_binds: f32,
    /// Descriptor set binds issued (`BindCounts::descriptor_set_calls`).
    pub set_calls: f32,
    pub buffer_binds: f32,
    /// The frame's CPU time split (`FrameTimings`), means per frame in milliseconds.
    pub cpu_ms: CpuTimes,
    /// The GPU's time split (`GpuTimings`), means in milliseconds over the frames that have it;
    /// none when no frame does (a GPU without timestamps).
    pub gpu_ms: Option<GpuTimes>,
}

/// `GpuTimings` in milliseconds, for the report. `total` is what the GPU took; a part isn't
/// always what its pass costs (see `GpuTimings`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct GpuTimes {
    pub total: f32,
    pub shadows: f32,
    pub textures: f32,
    pub main: f32,
}

impl GpuTimes {
    /// The mean of the GPU times `samples` have, in milliseconds.
    pub fn of(samples: &[Sample]) -> Option<Self> {
        let mut sum = GpuTimings::default();
        let mut frames = 0;
        for gpu in samples.iter().filter_map(|s| s.gpu) {
            sum += gpu;
            frames += 1;
        }
        if frames == 0 {
            return None;
        }
        let t = sum.scaled(1000.0 / frames as f32);
        Some(Self {
            total: t.total(),
            shadows: t.shadows,
            textures: t.textures,
            main: t.main,
        })
    }
}

/// `FrameTimings` in milliseconds, for the report.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct CpuTimes {
    pub update: f32,
    pub prepare: f32,
    pub sync: f32,
    pub wait: f32,
    pub draw_items: f32,
    pub sort: f32,
    pub pack: f32,
    pub upload: f32,
    pub record: f32,
    pub present: f32,
}

impl CpuTimes {
    /// The mean of `samples`' timings, in milliseconds.
    pub fn of(samples: &[Sample]) -> Self {
        let mut sum = FrameTimings::default();
        samples.iter().for_each(|s| sum += s.timings);
        let t = sum.scaled(1000.0 / samples.len().max(1) as f32);
        Self {
            update: t.update,
            prepare: t.prepare,
            sync: t.sync,
            wait: t.wait,
            draw_items: t.draw_items,
            sort: t.sort,
            pack: t.pack,
            upload: t.upload,
            record: t.record,
            present: t.present,
        }
    }
}

impl ViewResult {
    pub fn of(view: &str, samples: &[Sample]) -> Self {
        let n = samples.len().max(1) as f32;
        let mean = |f: &dyn Fn(&Sample) -> f32| samples.iter().map(f).sum::<f32>() / n;
        // Counted in integers: an f32 can't hold the sum of millions a frame.
        let triangles =
            |f: &dyn Fn(&Sample) -> usize| samples.iter().map(f).sum::<usize>() as f64 / n as f64;
        let frames: Vec<f32> = samples.iter().map(|s| s.frame).collect();
        let total: f32 = frames.iter().sum();
        Self {
            view: view.to_string(),
            frames: samples.len(),
            fps: if total > 0.0 {
                samples.len() as f32 / total
            } else {
                0.0
            },
            frame_ms: Times::of(&frames),
            collect_ms: mean(&|s| s.collect) * 1000.0,
            update_ms: mean(&|s| s.update) * 1000.0,
            draws: mean(&|s| s.draws as f32),
            draw_calls: mean(&|s| s.draw_calls as f32),
            culled: mean(&|s| s.culled as f32),
            shadow_draws: mean(&|s| s.shadow_draws as f32),
            shadow_draw_calls: mean(&|s| s.shadow_draw_calls as f32),
            triangles: triangles(&|s| s.triangles),
            shadow_triangles: triangles(&|s| s.shadow_triangles),
            nodes_updated: mean(&|s| s.nodes_updated as f32),
            pipeline_binds: mean(&|s| s.binds.pipelines as f32),
            set_binds: mean(&|s| s.binds.descriptor_sets as f32),
            set_calls: mean(&|s| s.binds.descriptor_set_calls as f32),
            buffer_binds: mean(&|s| s.binds.vertex_buffers as f32),
            cpu_ms: CpuTimes::of(samples),
            gpu_ms: GpuTimes::of(samples),
        }
    }

    /// One line for the screen and the log.
    pub fn summary(&self) -> String {
        format!(
            "{:<10} {:>4.0} fps  p95 {:>5.1} ms  worst {:>5.1} ms  collect {:>4.2} ms  {:>5.0} draws",
            self.view,
            self.fps,
            self.frame_ms.p95,
            self.frame_ms.worst,
            self.collect_ms,
            self.draws
        )
    }
}

/// How long the demo took to start, in seconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct LoadTimes {
    /// Loading the scene file: meshes, textures, shaders.
    pub scene: f32,
    /// Creating the nodes (the city and the extras).
    pub build: f32,
    /// From the start of the demo's creation to the end of its first frame (meshes and
    /// textures uploaded, pipelines created).
    pub first_frame: f32,
}

/// What a run measured, with what it ran on: written to the app's storage as JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Report {
    /// Seconds since 1970 when the run ended.
    pub time: u64,
    pub os: String,
    pub arch: String,
    /// `debug` or `release`.
    pub profile: String,
    /// The window's drawing area, in pixels.
    pub window: (u32, u32),
    pub level: String,
    /// The shadow map's size, or none for no shadows.
    pub shadow_map: Option<u32>,
    pub culling: bool,
    pub extras: bool,
    /// Vehicles with see-through windows, an interior and riders.
    pub interiors: bool,
    /// Rooms behind the buildings' windows, and shops.
    pub rooms: bool,
    /// Levels of detail: simpler people far away.
    #[serde(default)]
    pub lods: bool,
    pub msaa: u32,
    pub nodes: usize,
    pub cars: usize,
    pub people: usize,
    /// People standing (talking, waiting at the bus shelters: the extras).
    #[serde(default)]
    pub standing: usize,
    /// People riding in the cars, drivers included.
    pub riders: usize,
    /// Shopkeepers in the shops.
    pub shopkeepers: usize,
    pub load: LoadTimes,
    pub views: Vec<ViewResult>,
    /// Every camera's frames together.
    pub total: ViewResult,
}

impl Report {
    /// The OS, the processor architecture and the build profile of this build.
    pub fn platform() -> (String, String, String) {
        (
            std::env::consts::OS.to_string(),
            std::env::consts::ARCH.to_string(),
            if cfg!(debug_assertions) {
                "debug"
            } else {
                "release"
            }
            .to_string(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_warms_up_then_measures_each_camera() {
        assert_eq!(phase_at(0.0, 4), Phase::WarmUp);
        assert_eq!(phase_at(WARM_UP - 0.01, 4), Phase::WarmUp);
        assert_eq!(phase_at(WARM_UP, 4), Phase::View(0));
        assert_eq!(phase_at(WARM_UP + PER_VIEW + 0.01, 4), Phase::View(1));
        assert_eq!(phase_at(WARM_UP + 4.0 * PER_VIEW - 0.01, 4), Phase::View(3));
        assert_eq!(phase_at(WARM_UP + 4.0 * PER_VIEW, 4), Phase::Finished);

        let mut run = Run::new(2);
        let mut frames = 0;
        while run.phase() != Phase::Finished {
            run.next_frame();
            frames += 1;
        }
        // 2 s + 2 × 10 s at 60 frames a second, give or take one for rounding.
        assert!((frames as i32 - 22 * 60).abs() <= 1, "{frames}");
        assert_eq!(run.progress(), 1.0);
    }

    #[test]
    fn percentiles_by_nearest_rank() {
        let values: Vec<f32> = (1..=100).map(|v| v as f32).collect();
        assert_eq!(percentile(&values, 50.0), 50.0);
        assert_eq!(percentile(&values, 95.0), 95.0);
        assert_eq!(percentile(&values, 99.0), 99.0);
        assert_eq!(percentile(&values, 100.0), 100.0);
        assert_eq!(percentile(&[7.0], 50.0), 7.0);
        assert_eq!(percentile(&[1.0, 2.0, 3.0], 0.0), 1.0);
    }

    #[test]
    fn a_view_result_sums_its_frames_up() {
        let sample = |frame: f32, draws| Sample {
            frame,
            collect: 0.002,
            update: 0.001,
            draws,
            draw_calls: draws / 2,
            culled: 10,
            shadow_draws: 5,
            shadow_draw_calls: 2,
            triangles: draws * 1_000_001,
            shadow_triangles: 300,
            nodes_updated: 7,
            binds: BindCounts {
                pipelines: 4,
                descriptor_sets: 20,
                descriptor_set_calls: 30,
                vertex_buffers: 6,
            },
            timings: FrameTimings {
                wait: 0.004,
                pack: 0.001,
                ..FrameTimings::default()
            },
            gpu: None,
        };
        let samples: Vec<Sample> = (0..9)
            .map(|_| sample(0.010, 100))
            .chain([sample(0.050, 200)])
            .collect();
        let result = ViewResult::of("Street", &samples);
        assert_eq!(result.frames, 10);
        // 10 frames in 0.14 s.
        assert!((result.fps - 10.0 / 0.14).abs() < 0.01, "{}", result.fps);
        assert!((result.frame_ms.mean - 14.0).abs() < 1e-3);
        assert!((result.frame_ms.p50 - 10.0).abs() < 1e-3);
        assert!((result.frame_ms.worst - 50.0).abs() < 1e-3);
        assert!((result.collect_ms - 2.0).abs() < 1e-4);
        assert!((result.update_ms - 1.0).abs() < 1e-4);
        assert_eq!(result.draws, 110.0);
        assert_eq!(result.draw_calls, 55.0);
        assert_eq!(result.shadow_draw_calls, 2.0);
        assert_eq!(result.triangles, 110.0 * 1_000_001.0);
        assert_eq!(result.shadow_triangles, 300.0);
        assert_eq!(result.culled, 10.0);
        assert_eq!(result.nodes_updated, 7.0);
        assert_eq!(result.set_binds, 20.0);
        assert_eq!(result.set_calls, 30.0);
        assert!((result.cpu_ms.wait - 4.0).abs() < 1e-4);
        assert!((result.cpu_ms.pack - 1.0).abs() < 1e-4);
        assert_eq!(result.cpu_ms.sort, 0.0);
        assert_eq!(result.gpu_ms, None);
        // No frames: zeros, not NaN.
        let empty = ViewResult::of("Above", &[]);
        assert_eq!(
            (empty.fps, empty.frame_ms.mean, empty.draws),
            (0.0, 0.0, 0.0)
        );
    }

    #[test]
    fn gpu_times_are_means_over_the_frames_that_have_them() {
        let sample = |gpu| Sample {
            gpu,
            ..Sample::default()
        };
        let gpu = |shadows, main| {
            Some(GpuTimings {
                shadows,
                textures: 0.0,
                main,
            })
        };
        let samples = [
            sample(None),
            sample(gpu(0.001, 0.004)),
            sample(gpu(0.003, 0.006)),
        ];
        let times = GpuTimes::of(&samples).unwrap();
        assert!((times.shadows - 2.0).abs() < 1e-4);
        assert!((times.main - 5.0).abs() < 1e-4);
        assert!((times.total - 7.0).abs() < 1e-4);
        assert_eq!(GpuTimes::of(&[]), None);
        // In the report: numbers, or null without them.
        let json = |samples: &[Sample]| {
            serde_json::to_value(ViewResult::of("Street", samples)).unwrap()["gpu_ms"].clone()
        };
        assert!(json(&samples)["total"].is_number());
        assert!(json(&samples[..1]).is_null());
    }

    #[test]
    fn the_report_is_json() {
        let report = Report {
            level: "heavy".into(),
            shadow_map: None,
            views: vec![ViewResult::of("Street", &[Sample::default()])],
            ..Report::default()
        };
        let json = serde_json::to_value(&report).unwrap();
        assert_eq!(json["level"], "heavy");
        assert!(json["shadow_map"].is_null());
        assert_eq!(json["views"][0]["view"], "Street");
        assert!(json["views"][0]["frame_ms"]["p95"].is_number());
        assert!(json["load"]["first_frame"].is_number());
    }
}
