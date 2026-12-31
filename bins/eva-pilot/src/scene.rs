//! What is on the screen, as a short list a small model can read.

use serde::Serialize;
use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};

/// The most elements shown to the model: beyond this a small one gets lost,
/// and the prompt stops fitting in its context.
pub const MAX_SHOWN: usize = 70;
/// The most characters of a label or value shown.
const MAX_LABEL: usize = 70;

/// A rectangle in physical screen pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub struct Rect {
    /// Left edge.
    pub x: i32,
    /// Top edge.
    pub y: i32,
    /// Width.
    pub w: i32,
    /// Height.
    pub h: i32,
}

impl Rect {
    /// Its middle, where a click goes.
    pub fn center(&self) -> (i32, i32) {
        (self.x + self.w / 2, self.y + self.h / 2)
    }

    /// Whether the point is inside.
    pub fn contains(&self, (x, y): (i32, i32)) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

/// What kind of thing an element is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Something to press.
    Button,
    /// A link.
    Link,
    /// A checkbox, radio button or switch.
    Check,
    /// A place to type.
    Field,
    /// A menu entry.
    Menu,
    /// A tab.
    Tab,
    /// An entry of a list, tree or table.
    Item,
    /// Text to read; pressed only as a last resort.
    Text,
}

impl Kind {
    /// Its name in Spanish, for the model and for the person.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Button => "botón",
            Kind::Link => "enlace",
            Kind::Check => "casilla",
            Kind::Field => "campo",
            Kind::Menu => "menú",
            Kind::Tab => "pestaña",
            Kind::Item => "elemento",
            Kind::Text => "texto",
        }
    }
}

/// One thing on the screen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Element {
    /// What it is.
    pub kind: Kind,
    /// Its label.
    pub name: String,
    /// What it holds or its state; never read from a password field.
    pub value: String,
    /// Where it is.
    pub rect: Rect,
    /// Whether it can be used.
    pub enabled: bool,
    /// Whether it has the keyboard.
    pub focused: bool,
    /// Whether it is a password field.
    pub password: bool,
    /// Whether it was read from the picture (OCR) rather than told by the app.
    pub from_picture: bool,
}

/// The window in front.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct Scene {
    /// The program, e.g. `notepad.exe`.
    pub program: String,
    /// Its window title.
    pub title: String,
    /// Which window it is, so a click never lands on another one.
    pub window: isize,
    /// What it shows, in reading order. The model's numbers are positions here, from 1.
    pub elements: Vec<Element>,
}

/// `text` without accents, case or punctuation, words separated by one space.
pub fn plain(text: &str) -> String {
    let folded: String = text.nfd().filter(|c| !is_combining_mark(*c)).collect::<String>().to_lowercase();
    folded.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}

/// `text` on one line, cut to `max` characters.
pub fn short(text: &str, max: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= max {
        return line;
    }
    line.chars().take(max).collect::<String>() + "…"
}

impl Scene {
    /// Joins what the app told and what was read in the picture: a line of
    /// the picture that some element already says is dropped. Usable things
    /// come first when there is not room for everything.
    pub fn assemble(mut self, controls: Vec<Element>, picture: Vec<Element>) -> Scene {
        let useful = |e: &Element| {
            e.rect.w > 2 && e.rect.h > 2 && (e.kind == Kind::Field || !plain(&e.name).is_empty() || is_symbol(&e.name))
        };
        let mut kept: Vec<Element> = Vec::new();
        for element in controls.into_iter().filter(useful) {
            // A button and the text inside it are one thing.
            let repeated = kept.iter().any(|k| {
                plain(&k.name) == plain(&element.name)
                    && k.name.trim() == element.name.trim()
                    && (k.rect.contains(element.rect.center()) || element.rect.contains(k.rect.center()))
                    && (element.kind == Kind::Text || element.kind == k.kind)
            });
            if !repeated {
                kept.push(element);
            }
        }
        for line in picture.into_iter().filter(useful) {
            let said = plain(&line.name);
            let known = kept.iter().any(|k| {
                k.rect.contains(line.rect.center())
                    && (plain(&k.name).contains(&said) || plain(&k.value).contains(&said))
            });
            if !known {
                kept.push(line);
            }
        }
        if kept.len() > MAX_SHOWN {
            // Stable: within a rank, the order the window gave them.
            kept.sort_by_key(|e| match (e.focused, e.kind, e.enabled) {
                (true, ..) => 0,
                (_, Kind::Field, _) => 1,
                (_, Kind::Text, _) => 4,
                (_, Kind::Item, _) => 3,
                (.., false) => 3,
                _ => 2,
            });
            kept.truncate(MAX_SHOWN);
        }
        // Rows of 12 px, so things side by side read left to right.
        kept.sort_by_key(|e| (e.rect.center().1 / 12, e.rect.x));
        self.elements = kept;
        self
    }

    /// What the model calls each element: its kind and its name, and which
    /// one it is when several share them. Not a number: a small model that
    /// has to say one first picks it before thinking of the thing.
    pub fn labels(&self) -> Vec<String> {
        let mut labels: Vec<String> = Vec::with_capacity(self.elements.len());
        for e in &self.elements {
            let label = format!("{} «{}»", e.kind.name(), short(&e.name, MAX_LABEL));
            let mut this = label.clone();
            let mut nth = 1;
            while labels.contains(&this) {
                nth += 1;
                this = format!("{label} ({nth})");
            }
            labels.push(this);
        }
        labels
    }

    /// The element the model calls `label`.
    pub fn element(&self, label: &str) -> Option<&Element> {
        self.labels().iter().position(|l| l == label.trim()).and_then(|i| self.elements.get(i))
    }

    /// The same thing as `wanted` in this newer look at the window: same kind
    /// and label, the closest one if several.
    pub fn find_again(&self, wanted: &Element) -> Option<&Element> {
        let (x, y) = wanted.rect.center();
        self.elements.iter().filter(|e| e.kind == wanted.kind && e.name == wanted.name).min_by_key(|e| {
            let (ex, ey) = e.rect.center();
            (ex - x).abs() + (ey - y).abs()
        })
    }

    /// The list given to the model.
    pub fn describe(&self) -> String {
        let mut out = format!("Programa: {}\nVentana: {}\n", self.program, short(&self.title, 90));
        for (e, label) in self.elements.iter().zip(self.labels()) {
            out += &format!("- {label}");
            if e.password {
                out += " (contraseña)";
            } else if !e.value.trim().is_empty() && e.value != e.name {
                out += &format!(" = «{}»", short(&e.value, MAX_LABEL));
            } else if e.kind == Kind::Field {
                out += " (vacío)";
            }
            if e.focused {
                out += " (con el cursor)";
            }
            if !e.enabled {
                out += " (desactivado)";
            }
            out.push('\n');
        }
        out
    }
}

/// A label with no words that still names a button: «+», «=», «×».
fn is_symbol(name: &str) -> bool {
    let name = name.trim();
    !name.is_empty() && name.chars().count() <= 2 && !name.chars().any(|c| ('\u{e000}'..='\u{f8ff}').contains(&c))
}

/// Builders for tests, here because every module's tests need them.
#[cfg(test)]
pub(crate) mod fake {
    use super::*;

    pub fn element(kind: Kind, name: &str, x: i32, y: i32) -> Element {
        Element {
            kind,
            name: name.into(),
            value: String::new(),
            rect: Rect { x, y, w: 80, h: 24 },
            enabled: true,
            focused: false,
            password: false,
            from_picture: false,
        }
    }

    pub fn scene(elements: Vec<Element>) -> Scene {
        Scene { program: "notas.exe".into(), title: "Notas".into(), window: 7, elements }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::fake::element;
    use super::*;

    #[test]
    fn the_list_is_in_reading_order_and_every_name_is_one_thing() {
        let scene = Scene::default().assemble(
            vec![
                element(Kind::Button, "Abajo", 0, 300),
                element(Kind::Button, "Derecha", 200, 10),
                element(Kind::Button, "Izquierda", 0, 10),
            ],
            vec![],
        );
        let names: Vec<_> = scene.elements.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["Izquierda", "Derecha", "Abajo"]);
        assert!(scene.describe().contains("\n- botón «Abajo»\n"));
        assert!(scene.element("botón «Arriba»").is_none());

        let twice = fake::scene(vec![element(Kind::Button, "Ver", 0, 0), element(Kind::Button, "Ver", 0, 90)]);
        assert_eq!(twice.element("botón «Ver»").unwrap().rect.y, 0);
        assert_eq!(twice.element("botón «Ver» (2)").unwrap().rect.y, 90);
    }

    #[test]
    fn text_read_in_the_picture_is_added_only_if_no_control_says_it() {
        let mut same = element(Kind::Text, "guardar", 5, 5);
        same.from_picture = true;
        let mut other = element(Kind::Text, "Total: 40", 5, 200);
        other.from_picture = true;
        let scene = Scene::default().assemble(vec![element(Kind::Button, "Guardar", 0, 0)], vec![same, other]);
        assert_eq!(scene.elements.len(), 2);
        assert_eq!(scene.elements[1].name, "Total: 40");
    }

    #[test]
    fn a_button_and_the_text_in_it_are_one_but_different_symbols_are_not() {
        let scene = Scene::default().assemble(
            vec![
                element(Kind::Button, "Guardar", 0, 0),
                element(Kind::Text, "Guardar", 2, 2),
                element(Kind::Button, "+", 0, 100),
                element(Kind::Button, "-", 2, 102),
            ],
            vec![],
        );
        assert_eq!(scene.elements.len(), 3);
    }

    #[test]
    fn a_password_is_never_described() {
        let mut secret = element(Kind::Field, "Clave", 0, 0);
        secret.password = true;
        secret.value = "hunter2".into();
        let described = fake::scene(vec![secret]).describe();
        assert!(!described.contains("hunter2") && described.contains("contraseña"));
    }

    #[test]
    fn when_there_is_too_much_the_usable_things_stay() {
        let mut all: Vec<_> = (0..200).map(|i| element(Kind::Text, &format!("línea {i}"), 0, i * 30)).collect();
        all.push(element(Kind::Field, "Buscar", 0, 9000));
        let scene = Scene::default().assemble(all, vec![]);
        assert_eq!(scene.elements.len(), MAX_SHOWN);
        assert!(scene.elements.iter().any(|e| e.name == "Buscar"));
    }

    #[test]
    fn an_element_that_moved_is_found_again_and_one_that_left_is_not() {
        let old = element(Kind::Button, "Aceptar", 0, 0);
        let now = fake::scene(vec![element(Kind::Button, "Aceptar", 500, 0), element(Kind::Button, "Aceptar", 30, 0)]);
        assert_eq!(now.find_again(&old).unwrap().rect.x, 30);
        assert!(now.find_again(&element(Kind::Link, "Aceptar", 0, 0)).is_none());
    }
}
