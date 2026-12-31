//! `eva-pilot`: EVA looking at the screen and using it, from a terminal or
//! as a child of `eva-worker`.
//!
//! ```text
//! eva-pilot comprobar                    qué hay instalado y si todo es local
//! eva-pilot mirar ["pregunta"]           qué hay en la ventana; no toca nada
//! eva-pilot ensayar "pedido"             diría qué haría primero; no toca nada
//! eva-pilot guiar "pedido"               marca en pantalla dónde pulsar; no toca nada
//! eva-pilot hacer "pedido"               lo hace, a la vista, paso a paso
//! ```
//!
//! With `--eventos` it speaks JSON lines instead: `{"tipo":"paso"|"confirmar"|"fin",…}`
//! out, `{"confirmar":true|false}` or `{"parar":true}` in. The input closing
//! means whoever started it is gone, and stops it.

#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[cfg(windows)]
mod app {
    use eva_pilot::brain::answer_about;
    use eva_pilot::model::LocalModel;
    use eva_pilot::pilot::{Ending, Eyes, Face, Mode, Pilot};
    use eva_pilot::scene::Rect;
    use eva_pilot::stop::{Reason, Stop};
    use eva_pilot::win::{png, Capture, Marks, Reading, Watch, WindowsEyes, WindowsHands};
    use serde_json::json;
    use std::io::{BufRead, Write};
    use std::sync::mpsc::{channel, Receiver};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    const URL: &str = "http://127.0.0.1:11434/v1";
    const MODEL: &str = "qwen2.5:7b";
    /// How long a question to the person waits before it counts as a no.
    const ANSWER_TIME: Duration = Duration::from_secs(30);
    const USAGE: &str = "Uso: eva-pilot comprobar | mirar [\"pregunta\"] | ensayar|guiar|hacer \"pedido\"\n\
        Opciones: --modelo NOMBRE  --vision NOMBRE  --url http://127.0.0.1:PUERTO  --en SEGUNDOS  --eventos";

    struct Options {
        verb: String,
        said: String,
        model: String,
        vision: Option<String>,
        url: String,
        wait: u64,
        events: bool,
    }

    fn options() -> Option<Options> {
        let mut o = Options {
            verb: String::new(),
            said: String::new(),
            model: MODEL.into(),
            vision: None,
            url: URL.into(),
            wait: 0,
            events: false,
        };
        let mut args = std::env::args().skip(1);
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--modelo" => o.model = args.next()?,
                "--vision" => o.vision = Some(args.next()?),
                "--url" => o.url = args.next()?,
                "--en" => o.wait = args.next()?.parse().ok()?,
                "--eventos" => o.events = true,
                other if other.starts_with("--") => return None,
                other if o.verb.is_empty() => o.verb = other.into(),
                other => o.said = format!("{} {other}", o.said).trim().into(),
            }
        }
        (!o.verb.is_empty()).then_some(o)
    }

    fn emit(value: &serde_json::Value) {
        let mut out = std::io::stdout().lock();
        let _ = writeln!(out, "{value}");
        let _ = out.flush();
    }

    /// The marks on screen, and the words to whoever is listening.
    struct Screen {
        marks: Option<Marks>,
        events: bool,
        answers: Mutex<Receiver<bool>>,
        stop: Stop,
    }

    impl Face for Screen {
        fn show(&self, message: &str, at: Option<Rect>) {
            if let Some(marks) = &self.marks {
                marks.put(message, at);
            }
            if self.events {
                emit(&json!({"tipo": "paso", "texto": message}));
            } else {
                println!("→ {message}");
            }
        }

        fn confirm(&self, question: &str, why: &str) -> bool {
            if !self.events {
                return self.marks.as_ref().is_some_and(|m| m.confirm(question, why));
            }
            let Ok(answers) = self.answers.lock() else { return false };
            // An answer to an earlier question is not one to this.
            while answers.try_recv().is_ok() {}
            emit(&json!({"tipo": "confirmar", "pregunta": question, "porque": why}));
            let until = Instant::now() + ANSWER_TIME;
            while Instant::now() < until && self.stop.reason().is_none() {
                if let Ok(answer) = answers.recv_timeout(Duration::from_millis(50)) {
                    return answer;
                }
            }
            false
        }
    }

    /// Reads what the parent sends until it closes.
    fn listen(stop: Stop) -> Receiver<bool> {
        let (send, receive) = channel();
        std::thread::spawn(move || {
            for line in std::io::stdin().lock().lines().map_while(Result::ok) {
                let Ok(value) = serde_json::from_str::<serde_json::Value>(&line) else { continue };
                if value["parar"] == true {
                    stop.raise(Reason::Asked);
                } else if let Some(answer) = value["confirmar"].as_bool() {
                    let _ = send.send(answer);
                }
            }
            stop.raise(Reason::Asked);
        });
        receive
    }

    fn finish(o: &Options, end: &Ending) -> i32 {
        if o.events {
            emit(&json!({"tipo": "fin", "ok": end.done, "texto": end.message, "pasos": end.steps}));
        } else {
            println!("{} {}", if end.done { "✓" } else { "✗" }, end.message);
        }
        i32::from(!end.done)
    }

    fn failed(o: &Options, message: String) -> i32 {
        finish(o, &Ending { done: false, message, steps: Vec::new() })
    }

    pub fn run() -> i32 {
        let Some(o) = options() else {
            eprintln!("{USAGE}");
            return 2;
        };
        eva_pilot::win::prepare();
        let model = match LocalModel::new(&o.url, &o.model) {
            Ok(model) => model,
            Err(error) => return failed(&o, error.to_string()),
        };
        if o.wait > 0 {
            std::thread::sleep(Duration::from_secs(o.wait.min(60)));
        }
        let mode = match o.verb.as_str() {
            "comprobar" => return check(&o, &model),
            "mirar" => return look(&o, &model),
            "ensayar" => Mode::Rehearse,
            "guiar" => Mode::Guide,
            "hacer" => Mode::Act,
            _ => {
                eprintln!("{USAGE}");
                return 2;
            }
        };
        if o.said.is_empty() {
            eprintln!("{USAGE}");
            return 2;
        }
        if let Err(error) = model.check() {
            return failed(&o, error.to_string());
        }
        let stop = Stop::default();
        let answers = if o.events { listen(stop.clone()) } else { channel().1 };
        let watch = Watch::start(stop.clone());
        if mode == Mode::Act && watch.is_none() {
            return failed(&o, "No actúo: Windows no me deja vigilar el teclado y el mouse para detenerme.".into());
        }
        let footer = match mode {
            Mode::Act => "EVA controla el equipo. Mueve el mouse, pulsa una tecla o Esc para detenerla.",
            _ => "Solo te muestro dónde: no toco nada.",
        };
        let marks = if mode == Mode::Rehearse { None } else { Marks::start(footer) };
        if mode == Mode::Act && marks.is_none() {
            return failed(&o, "No actúo: no puedo mostrarte en pantalla lo que hago.".into());
        }
        let screen = Screen { marks, events: o.events, answers: Mutex::new(answers), stop: stop.clone() };
        if mode == Mode::Act {
            screen.show(&format!("Voy a: {}", o.said), None);
        }
        let eyes = WindowsEyes(Reading::WhenNeeded);
        let pilot =
            Pilot { eyes: &eyes, hands: &WindowsHands, brain: Arc::new(model), face: &screen, stop: stop.clone() };
        let end = pilot.run(&o.said, mode);
        if mode == Mode::Guide && end.done {
            // Until the person does it, or five seconds.
            let until = Instant::now() + Duration::from_secs(5);
            while Instant::now() < until && !matches!(stop.reason(), Some(Reason::Escape | Reason::Asked)) {
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        finish(&o, &end)
    }

    fn look(o: &Options, model: &LocalModel) -> i32 {
        let scene = match WindowsEyes(Reading::Always).look() {
            Ok(scene) => scene,
            Err(trouble) => return failed(o, trouble.to_string()),
        };
        if o.said.is_empty() {
            return finish(o, &Ending { done: true, message: format!("\n{}", scene.describe()), steps: Vec::new() });
        }
        let (model, picture) = match &o.vision {
            None => (model.clone(), None),
            Some(name) => match LocalModel::new(&o.url, name) {
                Ok(seeing) => {
                    let area = scene_area(&scene);
                    (seeing, area.and_then(|r| Capture::area(r, 1)).and_then(|c| png(&c)))
                }
                Err(error) => return failed(o, error.to_string()),
            },
        };
        if let Err(error) = model.check() {
            return failed(o, error.to_string());
        }
        match answer_about(&model, &o.said, &scene, picture.as_deref()) {
            Ok(message) => finish(o, &Ending { done: true, message, steps: Vec::new() }),
            Err(error) => failed(o, error.to_string()),
        }
    }

    /// The part of the screen the elements of a scene take up.
    fn scene_area(scene: &eva_pilot::scene::Scene) -> Option<Rect> {
        let left = scene.elements.iter().map(|e| e.rect.x).min()?;
        let top = scene.elements.iter().map(|e| e.rect.y).min()?;
        let right = scene.elements.iter().map(|e| e.rect.x + e.rect.w).max()?;
        let bottom = scene.elements.iter().map(|e| e.rect.y + e.rect.h).max()?;
        Some(Rect { x: left, y: top, w: right - left, h: bottom - top })
    }

    fn check(o: &Options, model: &LocalModel) -> i32 {
        let started = Instant::now();
        let scene = WindowsEyes(Reading::Always).look();
        let eyes = match &scene {
            Ok(s) => format!("{} cosas leídas en {} ms", s.elements.len(), started.elapsed().as_millis()),
            Err(trouble) => trouble.to_string(),
        };
        let brain = match model.check() {
            Ok(()) => format!("{} (en este equipo)", model.name()),
            Err(error) => error.to_string(),
        };
        let hands = Watch::start(Stop::default()).is_some();
        let done = scene.is_ok() && hands && model.check().is_ok();
        let message = format!(
            "Pantalla: {eyes}\n  Modelo: {brain}\n  Parada por mouse y teclado: {}",
            if hands { "lista" } else { "no disponible" }
        );
        finish(o, &Ending { done, message, steps: Vec::new() })
    }
}

fn main() {
    #[cfg(windows)]
    std::process::exit(app::run());
    #[cfg(not(windows))]
    {
        eprintln!("eva-pilot todavía solo ve y controla la pantalla en Windows.");
        std::process::exit(2);
    }
}
