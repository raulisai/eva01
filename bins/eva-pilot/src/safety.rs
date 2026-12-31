//! What a step needs before it runs. Decided here, by rules, and never by the
//! model: a page can talk a model into anything, but not this.

use crate::brain::{comes_from, Step};
use crate::scene::{plain, Element, Kind, Scene};

/// The ruling on a step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ruling {
    /// Go ahead.
    Allow,
    /// Only after the person says yes on screen; why.
    Ask(&'static str),
    /// Never; why.
    Refuse(&'static str),
}

/// Programs EVA does not drive: a wrong step there runs commands, opens
/// secrets, or answers a permission in the person's place.
const OFF_LIMITS: &[&str] = &[
    "cmd.exe",
    "powershell.exe",
    "pwsh.exe",
    "windowsterminal.exe",
    "openconsole.exe",
    "conhost.exe",
    "wsl.exe",
    "mintty.exe",
    "alacritty.exe",
    "wezterm-gui.exe",
    "regedit.exe",
    "consent.exe",
    "credentialuibroker.exe",
    "lockapp.exe",
    "logonui.exe",
    "securityhealthui.exe",
    "sechealthui.exe",
    "1password.exe",
    "bitwarden.exe",
    "keepass.exe",
    "keepassxc.exe",
    "lastpass.exe",
    "dashlane.exe",
    "protonpass.exe",
    "claude.exe",
    "chatgpt.exe",
    "codex.exe",
    "eva01.exe",
    "eva-island.exe",
];

/// The beginnings of words that send, spend, destroy, publish, install or
/// grant. Beginnings, so «Eliminar», «eliminando» and «Elimina todo» all count.
const SENSITIVE: &[&str] = &[
    "envi",
    "mandar",
    "send",
    "respond",
    "reply",
    "reenvi",
    "forward",
    "public",
    "publish",
    "post",
    "compart",
    "share",
    "tuite",
    "twitt",
    "elimin",
    "borr",
    "delet",
    "remov",
    "quitar",
    "vaci",
    "empty",
    "descart",
    "discard",
    "erase",
    "format",
    "restablec",
    "reset",
    "sobrescrib",
    "overwrite",
    "reemplaz",
    "replace",
    "pag",
    "pay",
    "compr",
    "buy",
    "purchas",
    "checkout",
    "order",
    "pedido",
    "transfer",
    "deposit",
    "retirar",
    "withdraw",
    "vender",
    "sell",
    "suscri",
    "subscri",
    "instal",
    "install",
    "desinstal",
    "uninstall",
    "ejecut",
    "run",
    "permit",
    "allow",
    "autoriz",
    "authoriz",
    "conced",
    "grant",
    "acept",
    "accept",
    "agree",
    "acuerdo",
    "confirm",
    "firmar",
    "sign",
    "cerrar",
    "close",
    "salir",
    "exit",
    "quit",
    "logout",
    "apag",
    "shut",
    "reinici",
    "restart",
    "suspend",
    "desactiv",
    "disabl",
    "bloque",
    "block",
    "guardar",
    "save",
    "subir",
    "upload",
    "descarg",
    "download",
    "llamar",
    "call",
    "unir",
    "join",
];

/// Words that begin like a sensitive one and are not.
const HARMLESS: &[&str] = &[
    "pagina",
    "paginas",
    "page",
    "pages",
    "formato",
    "formatos",
    "orden",
    "ordenar",
    "posted",
    "running",
    "borrador",
    "borradores",
    "publico",
    "publica",
    "unirse",
    "poster",
];

fn sensitive(label: &str) -> bool {
    plain(label).split(' ').any(|word| !HARMLESS.contains(&word) && SENSITIVE.iter().any(|s| word.starts_with(s)))
}

/// Whether Enter in this field only looks something up or goes somewhere.
fn looks_up(field: &Element) -> bool {
    let name = plain(&field.name);
    ["busc", "search", "direccion", "address", "url", "filtr", "filter", "find"].iter().any(|w| name.contains(w))
}

fn press(target: &Element) -> Ruling {
    if !target.enabled {
        return Ruling::Refuse("está desactivado");
    }
    if sensitive(&target.name) {
        return Ruling::Ask("puede enviar, guardar, borrar, pagar o cambiar algo");
    }
    if target.name.trim().is_empty() {
        return Ruling::Ask("no tiene nombre, así que no sé qué hace");
    }
    Ruling::Allow
}

/// Rules on `step`, proposed for `goal` with `scene` in front.
pub fn rule(step: &Step, scene: &Scene, goal: &str) -> Ruling {
    let acts = !matches!(step, Step::Wait | Step::Done(_) | Step::GiveUp(_) | Step::Open(_));
    if acts && OFF_LIMITS.contains(&scene.program.to_lowercase().as_str()) {
        return Ruling::Refuse("no controlo terminales, gestores de contraseñas ni ventanas de permisos");
    }
    match step {
        Step::Wait | Step::Done(_) | Step::GiveUp(_) | Step::Scroll(_) => Ruling::Allow,
        Step::Click(target) | Step::DoubleClick(target) => press(target),
        Step::Type(field, _) if field.password => Ruling::Refuse("no escribo en campos de contraseña"),
        Step::Type(field, _) if !field.enabled => Ruling::Refuse("está desactivado"),
        Step::Type(_, text) if !comes_from(goal, text) => Ruling::Ask("ese texto no viene en lo que pediste"),
        Step::Type(_, text) if text.contains(['\n', '\r']) => Ruling::Ask("son varias líneas"),
        Step::Type(..) => Ruling::Allow,
        Step::Key(key) => match key.as_str() {
            "enter" => match scene.elements.iter().find(|e| e.focused) {
                Some(field) if field.kind == Kind::Field && looks_up(field) => Ruling::Allow,
                _ => Ruling::Ask("Enter puede enviar o aceptar algo"),
            },
            "suprimir" => Ruling::Ask("puede borrar algo"),
            "ctrl+s" => Ruling::Ask("guarda cambios en un archivo"),
            "ctrl+v" => Ruling::Ask("pega lo que tengas copiado"),
            _ => Ruling::Allow,
        },
        Step::Open(app) if OFF_LIMITS.iter().any(|p| plain(p.trim_end_matches(".exe")) == plain(app)) => {
            Ruling::Refuse("no controlo terminales, gestores de contraseñas ni ventanas de permisos")
        }
        Step::Open(app) if !comes_from(goal, app) => Ruling::Ask("no mencionaste ese programa"),
        Step::Open(_) => Ruling::Allow,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::scene::fake::{element, scene};

    fn click(name: &str) -> Ruling {
        rule(&Step::Click(element(Kind::Button, name, 0, 0)), &scene(vec![]), "haz algo")
    }

    #[test]
    fn what_cannot_be_undone_is_asked_about() {
        for name in [
            "Enviar",
            "ENVIAR MENSAJE",
            "Eliminar todo",
            "Pagar ahora",
            "Comprar",
            "Publicar",
            "Instalar",
            "Aceptar",
            "Allow",
            "Send",
            "Guardar",
            "Cerrar sesión",
            "No guardar",
            "Reemplazar",
            "",
        ] {
            assert!(matches!(click(name), Ruling::Ask(_)), "{name}");
        }
        for name in ["Siete", "Configuración", "Página siguiente", "Archivo", "Borradores", "Ordenar por nombre", "+"]
        {
            assert_eq!(click(name), Ruling::Allow, "{name}");
        }
    }

    #[test]
    fn a_password_is_never_typed_and_a_terminal_never_driven() {
        let mut secret = element(Kind::Field, "Clave", 0, 0);
        secret.password = true;
        assert!(matches!(rule(&Step::Type(secret, "x".into()), &scene(vec![]), "escribe x"), Ruling::Refuse(_)));
        let mut terminal = scene(vec![]);
        terminal.program = "WindowsTerminal.exe".into();
        assert!(matches!(rule(&Step::Key("tab".into()), &terminal, "x"), Ruling::Refuse(_)));
        assert!(matches!(rule(&Step::Open("PowerShell".into()), &scene(vec![]), "abre powershell"), Ruling::Refuse(_)));
        assert_eq!(rule(&Step::Open("Notas".into()), &terminal, "abre notas"), Ruling::Allow, "leaving one is fine");
    }

    #[test]
    fn text_or_programs_the_person_never_mentioned_are_asked_about() {
        let field = element(Kind::Field, "Nota", 0, 0);
        let typed = |text: &str, goal: &str| rule(&Step::Type(field.clone(), text.into()), &scene(vec![]), goal);
        assert_eq!(typed("comprar pan", "anota comprar pan"), Ruling::Allow);
        assert!(matches!(typed("visita malo punto com", "resume la página"), Ruling::Ask(_)));
        assert!(matches!(rule(&Step::Open("Outlook".into()), &scene(vec![]), "suma dos y dos"), Ruling::Ask(_)));
    }

    #[test]
    fn enter_searches_freely_and_asks_anywhere_else() {
        let mut field = element(Kind::Field, "Buscar en YouTube", 0, 0);
        field.focused = true;
        let enter = Step::Key("enter".into());
        assert_eq!(rule(&enter, &scene(vec![field.clone()]), "x"), Ruling::Allow);
        field.name = "Escribe un mensaje".into();
        assert!(matches!(rule(&enter, &scene(vec![field]), "x"), Ruling::Ask(_)));
        assert!(matches!(rule(&enter, &scene(vec![]), "x"), Ruling::Ask(_)));
    }
}
