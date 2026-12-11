use std::{
    io::{self, Read},
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::Duration,
};

use eframe::egui::{self, RichText, TextEdit, Ui};

#[derive(Default)]
pub struct Terminal {
    input: String,
    output: String,
    run: Option<Run>,
}

struct Run {
    child: Child,
    streams: [Receiver<Vec<u8>>; 2],
}

impl Terminal {
    pub fn poll(&mut self, ctx: &egui::Context) {
        let Some(run) = self.run.as_mut() else { return };
        let status = run.child.try_wait();
        for stream in &run.streams {
            while let Ok(bytes) = stream.try_recv() {
                self.output.push_str(&String::from_utf8_lossy(&bytes));
            }
        }
        if self.output.len() > 64 * 1024 {
            let start = self
                .output
                .ceil_char_boundary(self.output.len() - 64 * 1024);
            self.output.drain(..start);
        }
        match status {
            Ok(Some(status)) => {
                // Restore tail output after the process exits and pipe writers close.
                for stream in &run.streams {
                    while let Ok(bytes) = stream.recv_timeout(Duration::from_millis(5)) {
                        self.output.push_str(&String::from_utf8_lossy(&bytes));
                    }
                }
                self.output.push_str(&format!("\n[{status}]\n"));
                self.run = None;
            }
            Ok(None) => ctx.request_repaint_after(Duration::from_millis(80)),
            Err(err) => {
                self.output.push_str(&format!("\n[{err}]\n"));
                self.run = None;
            }
        }
    }

    pub fn show(&mut self, ui: &mut Ui, root: Option<&Path>, es: bool) {
        let label = |spanish, english| if es { spanish } else { english };
        let Some(root) = root else {
            ui.label(label(
                "Abre un proyecto para usar la terminal.",
                "Open a project to use the terminal.",
            ));
            return;
        };
        ui.label(RichText::new(root.display().to_string()).monospace().weak());
        let available = (ui.available_height() - 64.0).max(70.0);
        egui::ScrollArea::vertical()
            .max_height(available)
            .stick_to_bottom(true)
            .show(ui, |ui| {
                ui.add(
                    egui::Label::new(RichText::new(&self.output).monospace())
                        .selectable(true)
                        .wrap(),
                );
            });
        ui.add_space(6.0);
        let edit = ui.add(
            TextEdit::singleline(&mut self.input)
                .font(egui::TextStyle::Monospace)
                .hint_text(label("Escribe un comando local", "Enter a local command"))
                .desired_width(f32::INFINITY),
        );
        ui.horizontal(|ui| {
            let enter = edit.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            if ui
                .add_enabled(
                    self.run.is_none() && !self.input.trim().is_empty(),
                    egui::Button::new(label("Ejecutar", "Run")),
                )
                .clicked()
                || (enter && self.run.is_none() && !self.input.trim().is_empty())
            {
                match spawn(root, &self.input) {
                    Ok(run) => {
                        self.output.push_str(&format!("\n> {}\n", self.input));
                        self.input.clear();
                        self.run = Some(run);
                    }
                    Err(err) => self.output.push_str(&format!("\n{err}\n")),
                }
            }
            if ui
                .add_enabled(
                    self.run.is_some(),
                    egui::Button::new(label("Detener", "Stop")),
                )
                .clicked()
                && let Some(run) = self.run.as_mut()
                && let Err(err) = run.child.kill()
            {
                self.output.push_str(&format!("\n{err}\n"));
            }
            if ui.button(label("Limpiar", "Clear")).clicked() {
                self.output.clear();
            }
        });
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        if let Some(run) = self.run.as_mut() {
            let _ = run.child.kill();
            let _ = run.child.wait();
        }
    }
}

fn spawn(root: &Path, input: &str) -> io::Result<Run> {
    let mut command = if cfg!(windows) {
        let mut command = Command::new("powershell.exe");
        command.args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            input,
        ]);
        command
    } else {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", input]);
        command
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let mut child = command
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("Missing stdout pipe"))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| io::Error::other("Missing stderr pipe"))?;
    Ok(Run {
        child,
        streams: [collect(stdout), collect(stderr)],
    })
}

fn collect(mut pipe: impl Read + Send + 'static) -> Receiver<Vec<u8>> {
    let (sender, receiver) = mpsc::sync_channel(32);
    thread::spawn(move || {
        let mut buffer = [0; 4096];
        while let Ok(count) = pipe.read(&mut buffer) {
            if count == 0 || sender.send(buffer[..count].to_vec()).is_err() {
                break;
            }
        }
    });
    receiver
}
