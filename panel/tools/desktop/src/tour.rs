//! Scripted screen tour for the documentation site.
//!
//! Each scene in the TOML script starts from a fresh offline demo and runs
//! its steps on a virtual clock at 30 frames per second. `snap` saves the
//! current frame as `cgs1-NAME.png`. Frames between `record` and `stop`
//! become `cgs1-NAME.mp4` and `cgs1-NAME.gif`. ffmpeg does the encoding.
//!
//! Steps, written as a string or a one-key table:
//! - `"home"`: cancel input and return to the readings page
//! - `"history"`: open the chart of the main reading
//! - `{ tap = [x, y] }`, `{ hold = [x, y, ms] }`
//! - `{ swipe = "left" | "right" | "up" | "down" }`
//! - `{ drag = [x1, y1, x2, y2, ms] }`
//! - `{ wait = seconds }`
//! - `{ menu = "Pm25" }`: open a settings tile, named as in `MENU_PAGES`
//! - `{ clock = seconds }`: move the demo clock forward
//! - `"outdoor"`: hand the demo forecast to the panel as a station feed, so
//!   the screen savers show the weather and AQI as they do on a device
//! - `{ effect = "slide" | "cover" | "parallax" }`, `{ wrap = bool }`
//! - `{ snap = "name" }`, `{ record = "name" }`, `"stop"`
//!
//! The optional `[demo]` table replaces the flat simulated readings with a
//! daily cycle that ends at the demo clock. Charts of simulated data are
//! labelled in UTC, so the curves follow UTC unless `utc_offset` moves them
//! by whole hours. `gaps` lists quarter-hours such as `"06:15"`, in the same
//! time, left empty in the day chart.
use crate::Demo;
use air_display::{
    nav::{menu_tap, Page, MENU_PAGES},
    screen::EFFECTS,
    touch::Pointer,
    Result, SIDE,
};
use egui::pos2;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use toml::Value;

mod data;

const FPS: u32 = 30;
const FRAME: Duration = Duration::from_nanos(1_000_000_000 / FPS as u64);

struct Run {
    demo: Demo,
    now: Duration,
    out: PathBuf,
    clip: Option<(String, Vec<u8>)>,
    state: serde_json::Value,
    outdoor: bool,
}

impl Run {
    /// Demo forecasts stay off the savers, so leave the demo mode at the
    /// same moment and replay the forecast as a station feed.
    fn feed_outdoor(&mut self) -> Result<()> {
        if !self.outdoor {
            return Ok(());
        }
        let clock = self.state["forecast"]["clock_s"]
            .as_i64()
            .ok_or("missing forecast clock")?;
        let mut live = self.state.clone();
        live["simulated"] = false.into();
        live["now_ms"] = (clock * 1000).into();
        self.demo.ui.app.observe(&live)?;
        // A station feed is accepted only for the city it was fetched for.
        let nav = &mut self.demo.ui.app;
        // Outside the demo the savers read the device's local clock.
        let local = nav.screen.prefs.clock.local(nav.screen.unix);
        nav.screen.seconds = u32::from(local.hour()) * 3600
            + u32::from(local.minute()) * 60
            + u32::from(local.second());
        nav.screen.prefs.location =
            air_display::ui::settings::location::Selection::from_key("Europe/Moscow");
        let mut feed = self.state["forecast"].clone();
        feed["source"] = "open_meteo_v1".into();
        feed["city"] = "Europe/Moscow".into();
        // A station feed dates each day at local noon and has no demo clock.
        if let Some(f) = feed.as_object_mut() {
            f.remove("clock_s");
        }
        for day in feed["daily"].as_array_mut().into_iter().flatten() {
            if let Some(at) = day["at_s"].as_i64() {
                day["at_s"] = (at + 12 * 3600).into();
            }
        }
        nav.outdoor_update(Some(Ok(&feed)));
        Ok(())
    }

    /// Advance the clock by one frame, draw it and keep it if recording.
    fn frame(&mut self) -> Result<()> {
        self.now += FRAME;
        self.demo.ui.app.tick_ui(self.now);
        self.demo.poll(Instant::now());
        self.demo.render()?;
        if let Some((_, frames)) = &mut self.clip {
            frames.extend_from_slice(self.demo.pixels.as_flattened());
        }
        Ok(())
    }

    fn input(&mut self, event: Pointer) -> Result<()> {
        self.demo.ui.app.input_at(event, self.now);
        self.frame()
    }

    fn drag(&mut self, from: [f32; 2], to: [f32; 2], ms: f32) -> Result<()> {
        self.input(Pointer::button(from[0], from[1], true))?;
        let steps = (ms / 1000. * FPS as f32).round().max(1.) as usize;
        for i in 1..=steps {
            let t = i as f32 / steps as f32;
            let at = pos2(
                from[0] + (to[0] - from[0]) * t,
                from[1] + (to[1] - from[1]) * t,
            );
            self.input(Pointer::Move(at.into()))?;
        }
        self.input(Pointer::button(to[0], to[1], false))
    }

    fn wait(&mut self, seconds: f64) -> Result<()> {
        for _ in 0..(seconds * FPS as f64).round() as usize {
            self.frame()?;
        }
        Ok(())
    }

    fn step(&mut self, step: &Value) -> Result<()> {
        if let Some(word) = step.as_str() {
            return match word {
                "home" => {
                    let nav = &mut self.demo.ui.app;
                    nav.screen.wake(self.now);
                    nav.input_at(Pointer::Cancel, self.now);
                    nav.navigation.motion.cancel();
                    nav.navigation.page = Page::Sensors;
                    nav.navigation.scroll = 0.;
                    self.frame()
                }
                "stop" => self.stop(),
                "outdoor" => {
                    self.outdoor = true;
                    self.feed_outdoor()?;
                    self.frame()
                }
                "history" => self.step(&Value::Table(toml::Table::from_iter([(
                    "history".into(),
                    true.into(),
                )]))),
                _ => Err(format!("unknown step {word:?}").into()),
            };
        }
        let table = step.as_table().filter(|t| t.len() == 1);
        let (key, value) = table
            .and_then(|t| t.iter().next())
            .ok_or_else(|| format!("a step needs one key: {step}"))?;
        let numbers = || -> Result<Vec<f32>> {
            value
                .as_array()
                .ok_or(format!("{key} needs numbers"))?
                .iter()
                .map(|v| {
                    v.as_float()
                        .or(v.as_integer().map(|i| i as f64))
                        .map(|f| f as f32)
                        .ok_or_else(|| format!("{key} needs numbers").into())
                })
                .collect()
        };
        let text = || {
            value
                .as_str()
                .ok_or_else(|| format!("{key} needs a string"))
        };
        match key.as_str() {
            "tap" => match numbers()?[..] {
                [x, y] => {
                    self.input(Pointer::button(x, y, true))?;
                    self.input(Pointer::button(x, y, false))
                }
                _ => Err("tap = [x, y]".into()),
            },
            "history" => {
                // The button sits lower for readings without an index line.
                let y = self.demo.ui.app.history_button_y() + 40.;
                self.input(Pointer::button(655., y, true))?;
                self.input(Pointer::button(655., y, false))
            }
            "hold" => match numbers()?[..] {
                [x, y, ms] => {
                    self.input(Pointer::button(x, y, true))?;
                    self.wait(ms as f64 / 1000.)?;
                    self.input(Pointer::button(x, y, false))
                }
                _ => Err("hold = [x, y, ms]".into()),
            },
            "drag" => match numbers()?[..] {
                [x1, y1, x2, y2, ms] => self.drag([x1, y1], [x2, y2], ms),
                _ => Err("drag = [x1, y1, x2, y2, ms]".into()),
            },
            "swipe" => {
                let (from, to) = match text()? {
                    "left" => ([620., 350.], [100., 350.]),
                    "right" => ([100., 350.], [620., 350.]),
                    "up" => ([360., 600.], [360., 150.]),
                    "down" => ([360., 150.], [360., 600.]),
                    other => return Err(format!("unknown swipe {other:?}").into()),
                };
                self.drag(from, to, 250.)
            }
            "wait" => self.wait(
                value
                    .as_float()
                    .or(value.as_integer().map(|i| i as f64))
                    .ok_or("wait needs seconds")?,
            ),
            "menu" => {
                let name = text()?;
                let page = MENU_PAGES
                    .into_iter()
                    .find(|p| format!("{p:?}").trim_end_matches("(Main)") == name)
                    .ok_or_else(|| format!("no settings tile {name:?}"))?;
                let (scroll, at) = menu_tap(page).ok_or("tile outside the menu")?;
                let nav = &mut self.demo.ui.app;
                nav.navigation.motion.cancel();
                nav.navigation.page = Page::Menu;
                nav.navigation.scroll = scroll;
                self.frame()?;
                self.input(Pointer::button(at.x, at.y, true))?;
                self.input(Pointer::button(at.x, at.y, false))
            }
            "clock" => {
                // The demo clock is the simulated time plus a fixed start.
                let seconds = value.as_integer().ok_or("clock needs whole seconds")?;
                let state = &mut self.state;
                let now = state["now_ms"].as_i64().ok_or("missing now_ms")? + seconds * 1000;
                state["now_ms"] = now.into();
                if let Some(v) = state["forecast"]["clock_s"].as_i64() {
                    state["forecast"]["clock_s"] = (v + seconds).into();
                }
                self.demo.ui.app.observe(state)?;
                self.feed_outdoor()?;
                self.frame()
            }
            "effect" => {
                let name = text()?;
                self.demo.ui.app.screen.prefs.effect = EFFECTS
                    .into_iter()
                    .find(|e| format!("{e:?}").eq_ignore_ascii_case(name))
                    .ok_or_else(|| format!("unknown effect {name:?}"))?;
                Ok(())
            }
            "wrap" => {
                self.demo.ui.app.screen.prefs.wrap =
                    value.as_bool().ok_or("wrap needs true or false")?;
                Ok(())
            }
            "snap" => {
                let name = text()?.to_owned();
                self.demo.render()?;
                let path = self.out.join(format!("cgs1-{name}.png"));
                ffmpeg(
                    self.demo.pixels.as_flattened(),
                    &["-frames:v", "1", "-update", "1"],
                    &path,
                )
            }
            "record" => {
                if self.clip.is_some() {
                    return Err("record before stop".into());
                }
                self.clip = Some((text()?.to_owned(), Vec::new()));
                Ok(())
            }
            _ => Err(format!("unknown step {key:?}").into()),
        }
    }

    fn stop(&mut self) -> Result<()> {
        let (name, frames) = self.clip.take().ok_or("stop without record")?;
        let base = self.out.join(format!("cgs1-{name}"));
        ffmpeg(
            &frames,
            &[
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                "-crf",
                "18",
                "-movflags",
                "+faststart",
            ],
            &base.with_extension("mp4"),
        )?;
        ffmpeg(
            &frames,
            &[
                "-vf",
                "split[a][b];[a]palettegen=stats_mode=diff[p];[b][p]paletteuse=dither=bayer:bayer_scale=5:diff_mode=rectangle",
            ],
            &base.with_extension("gif"),
        )
    }
}

/// Encode raw BGRA frames. The alpha byte is ignored: the panel leaves it unset.
fn ffmpeg(frames: &[u8], args: &[&str], path: &Path) -> Result<()> {
    let size = format!("{SIDE}x{SIDE}");
    let rate = FPS.to_string();
    let mut child = Command::new("ffmpeg")
        .args([
            "-y",
            "-loglevel",
            "error",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "bgr0",
        ])
        .args(["-s", &size, "-r", &rate, "-i", "-"])
        .args(args)
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| format!("ffmpeg: {e}"))?;
    child.stdin.take().unwrap().write_all(frames)?;
    if !child.wait()?.success() {
        return Err(format!("ffmpeg failed for {}", path.display()).into());
    }
    println!("{}", path.display());
    Ok(())
}

/// Run every scene, or only those whose name contains `only`.
pub fn run(data: &Path, script: &Path, out: &Path, only: Option<&str>) -> Result<()> {
    let doc: toml::Table = fs::read_to_string(script)?.parse()?;
    let scenes = doc
        .get("scene")
        .and_then(Value::as_array)
        .ok_or("the script needs [[scene]] entries")?;
    fs::create_dir_all(out)?;
    let (mut state, mut day, mut month) = Demo::load(data)?;
    if let Some(demo) = doc.get("demo") {
        stage(demo, &mut state, &mut day, &mut month)?;
    }
    let mut count = 0;
    for scene in scenes {
        let name = scene
            .get("name")
            .and_then(Value::as_str)
            .ok_or("a scene needs a name")?;
        if only.is_some_and(|o| !name.contains(o)) {
            continue;
        }
        let steps = scene
            .get("steps")
            .and_then(Value::as_array)
            .ok_or("a scene needs steps")?;
        let mut run = Run {
            demo: Demo::from_data(state.clone(), day.clone(), month.clone())?,
            now: Duration::from_secs(1),
            out: out.to_owned(),
            clip: None,
            outdoor: false,
            state: state.clone(),
        };
        run.frame()?;
        for (i, step) in steps.iter().enumerate() {
            run.step(step)
                .map_err(|e| format!("scene {name}, step {}: {e}", i + 1))?;
        }
        if run.clip.is_some() {
            return Err(format!("scene {name}: record without stop").into());
        }
        count += 1;
    }
    if count == 0 {
        return Err("no scene matched".into());
    }
    Ok(())
}

fn stage(
    demo: &Value,
    state: &mut serde_json::Value,
    day: &mut serde_json::Value,
    month: &mut serde_json::Value,
) -> Result<()> {
    let end_ms = data::demo_end_ms(state).ok_or("the demo needs the weather example")?;
    let offset = demo
        .get("utc_offset")
        .map(|v| {
            v.as_float()
                .or(v.as_integer().map(|i| i as f64))
                .ok_or("utc_offset needs hours")
        })
        .transpose()?
        .unwrap_or(0.);
    let mut gaps = Vec::new();
    for gap in demo
        .get("gaps")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let (h, m) = gap
            .as_str()
            .and_then(|g| g.split_once(':'))
            .and_then(|(h, m)| Some((h.parse::<i64>().ok()?, m.parse::<i64>().ok()?)))
            .ok_or("gaps are local times such as \"00:15\"")?;
        gaps.push(h * 60 + m);
    }
    data::stage(state, day, month, end_ms, offset, &gaps);
    Ok(())
}
