pub mod demo;
pub mod monolith;
pub mod orb_rush;
pub mod template;

/// Game selected on the command line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameChoice {
    OrbRush,
    Demo,
    Template,
    Monolith,
}

fn choice_from_name(name: &str) -> GameChoice {
    match name {
        "demo" => GameChoice::Demo,
        "orb-rush" => GameChoice::OrbRush,
        "template" => GameChoice::Template,
        "monolith" => GameChoice::Monolith,
        _ => GameChoice::OrbRush,
    }
}

/// Parse `--game <name>` from the arguments. The default game is Orb Rush.
pub fn game_choice<I, S>(args: I) -> GameChoice
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut args = args.into_iter().map(|arg| arg.as_ref().to_string());
    while let Some(arg) = args.next() {
        if arg == "--game" {
            if let Some(value) = args.next() {
                return choice_from_name(&value);
            }
            break;
        }
        if let Some(value) = arg.strip_prefix("--game=") {
            return choice_from_name(value);
        }
    }
    GameChoice::OrbRush
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn game_choice_defaults_to_orb_rush() {
        assert_eq!(game_choice(Vec::<String>::new()), GameChoice::OrbRush);
        assert_eq!(game_choice(["--fullscreen"]), GameChoice::OrbRush);
        assert_eq!(game_choice(["--game"]), GameChoice::OrbRush);
    }

    #[test]
    fn game_choice_parses_demo_orb_rush_template_and_monolith() {
        assert_eq!(game_choice(["--game", "demo"]), GameChoice::Demo);
        assert_eq!(game_choice(["--game", "orb-rush"]), GameChoice::OrbRush);
        assert_eq!(game_choice(["--game", "template"]), GameChoice::Template);
        assert_eq!(game_choice(["--game", "monolith"]), GameChoice::Monolith);
        assert_eq!(game_choice(["--game=demo"]), GameChoice::Demo);
        assert_eq!(game_choice(["--game=orb-rush"]), GameChoice::OrbRush);
        assert_eq!(game_choice(["--game=template"]), GameChoice::Template);
        assert_eq!(game_choice(["--game=monolith"]), GameChoice::Monolith);
        assert_eq!(game_choice(["--other", "--game", "demo"]), GameChoice::Demo);
        assert_eq!(game_choice(["--other", "--game=monolith"]), GameChoice::Monolith);
        assert_eq!(game_choice(["--game", "unknown"]), GameChoice::OrbRush);
    }
}
