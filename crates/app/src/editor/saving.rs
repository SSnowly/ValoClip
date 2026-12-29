use super::*;

impl Editor {
    pub(super) fn choose_folder(&mut self, cx: &mut Context<Self>) {
        let options = gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Save clips here".into()),
        };
        let answer = cx.prompt_for_paths(options);
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(dirs))) = answer.await
                && let Some(dir) = dirs.into_iter().next()
            {
                let _ = this.update(cx, |this, cx| {
                    this.settings.clip_folder = Some(dir);
                    this.settings.save(cx);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(super) fn copy(&mut self, file: &std::path::Path) {
        if crate::windows::copy_file(file) {
            self.copied = Some(file.to_owned());
        } else {
            self.note = Some("Couldn't copy it. Try again.".into());
        }
    }

    pub(super) fn clip_title(&self, from: f64, to: f64) -> String {
        let inside: Vec<Moment> = self.all_moments().into_iter().filter(|m| m.from >= from && m.to <= to).collect();
        let best = inside.iter().max_by_key(|m| if m.kind == Kind::Kill { m.who.len() } else { 0 });
        match best {
            Some(m) if m.kind == Kind::Kill && m.who.len() > 1 => format!("R{} {}", m.round, m.title()),
            Some(m) => format!("R{} {} {}", m.round, if m.kind == Kind::Kill { "kill" } else { "death" }, m.title()),
            None => clock(from).replace(':', "."),
        }
    }

    pub(super) fn save(&mut self, ask: bool, cx: &mut Context<Self>) {
        if self.exporting.is_some() {
            return;
        }
        let Some((from, to)) = self.clip else {
            let now = self.now();
            let (a, b) = (now - self.settings.before, now + self.settings.after);
            self.set_clip(Some((a.max(0.0), b.min(self.length()))));
            cx.notify();
            return;
        };
        let Some(m) = self.session().and_then(|s| s.matches.get(self.game)) else { return };
        let name = format!("{} {}", m.map.name, self.clip_title(from, to))
            .replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], "");
        let dir = self.settings.folder();
        if !ask {
            return self.write(from, to, export::free_name(&dir, &name), cx);
        }
        let _ = std::fs::create_dir_all(&dir);
        let answer = cx.prompt_for_new_path(&dir, Some(&format!("{name}.mp4")));
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(file))) = answer.await {
                let file = if file.extension().is_some_and(|e| e.eq_ignore_ascii_case("mp4")) {
                    file
                } else {
                    PathBuf::from(format!("{}.mp4", file.display()))
                };
                let _ = this.update(cx, |this, cx| this.write(from, to, file, cx));
            }
        })
        .detach();
    }

    pub(super) fn write(&mut self, from: f64, to: f64, out: PathBuf, cx: &mut Context<Self>) {
        let Some((s, m)) = self.session().and_then(|s| Some((s, s.matches.get(self.game)?))) else { return };
        if self.exporting.is_some() {
            return;
        }
        let video = s.recording.file.clone();
        let clip = Clip {
            file: out.clone(),
            recording: video.clone(),
            game: m.id.clone(),
            map: m.map.name.clone(),
            title: self.clip_title(from, to),
            from,
            to,
            made: jiff::Timestamp::now(),
        };
        let ffmpeg = bundled("ffmpeg.exe", "ffmpeg/ffmpeg.exe");
        self.exporting = Some(0.0);
        self.note = None;
        self.saved = None;
        self.copied = None;
        cx.notify();
        let (tx, mut rx) = futures::channel::mpsc::unbounded();
        let job = cx.background_executor().spawn(async move {
            export::clip(&ffmpeg, &video, from, to, &out, |p| drop(tx.unbounded_send(p)))?;
            let size = out.metadata()?.len();
            clips::add(clip.clone())?;
            anyhow::Ok((clip, size))
        });
        cx.spawn(async move |this, cx| {
            while let Some(p) = rx.next().await {
                let _ = this.update(cx, |this, cx| {
                    this.exporting = Some(p);
                    cx.notify();
                });
            }
            let done = job.await;
            let _ = this.update(cx, |this, cx| {
                this.exporting = None;
                match done {
                    Ok((c, size)) => {
                        this.saved = Some(c.file.clone());
                        this.sizes.insert(c.file.clone(), size);
                        this.thumbs.remove(&c.file);
                        this.clips.retain(|o| o.file != c.file);
                        this.clips.insert(0, c);
                    }
                    Err(e) => this.note = Some(format!("Couldn't save the clip: {e}")),
                }
                cx.notify();
            });
        })
        .detach();
    }
}
