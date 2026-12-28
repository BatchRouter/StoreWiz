//! A numbered picker for the standard StoreWiz library. The window and the
//! picker share the same package checks and the same ExeWiz installation jobs.

use std::io::{self, IsTerminal, Write};

use crate::exewiz::{self, Ewiz};
use crate::jobs::{self, Action, Task};
use crate::library::{self, App, Package};
use crate::net::Failure;
use crate::settings::{self, Folders, Origin, STANDARD_LIBRARY};
use crate::setup;

const HELP: &str = "StoreWiz

  storewiz                      Open the desktop store
  storewiz --terminal           Choose several apps by number, then review and install
  storewiz --plain              Same numbered menu for screen readers
  storewiz --list               List the standard library and platform support
  storewiz --dry-run [APP ...]  Preview compatible downloads, e.g. --dry-run CopyWiz ZipWiz
  storewiz --get-exewiz         Set up the ExeWiz launcher for this account
  storewiz --version            Print the StoreWiz version
  storewiz --help               Show this help

Use the desktop store for updates, removal and additional libraries.";

#[cfg(windows)]
pub fn attach_console() {
    // The GUI subsystem keeps a double-click from opening a console. Attach
    // to the calling shell for command-line use. A caller that starts us with
    // redirected standard handles keeps its pipes (STARTF_USESTDHANDLES).
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn AttachConsole(process: u32) -> i32;
    }
    // SAFETY: ATTACH_PARENT_PROCESS is a constant. No pointers are passed.
    // Returning 0 leaves inherited file and pipe handles usable.
    unsafe { AttachConsole(u32::MAX) };
}

type CliResult<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub fn run(option: &str, names: Vec<String>) -> CliResult<()> {
    let interactive = match (option, names.is_empty()) {
        ("--help" | "-h", true) => {
            writeln!(io::stdout(), "{HELP}")?;
            return Ok(());
        }
        ("--list", true) | ("--dry-run", _) => false,
        ("--terminal" | "--plain", true) => true,
        _ => return Err("Unknown arguments. Run storewiz --help for usage.".into()),
    };
    if interactive && !(io::stdin().is_terminal() && io::stdout().is_terminal()) {
        return Err("Choose apps in an interactive terminal. For a preview, use --dry-run.".into());
    }
    let folders = settings::folders()?;
    if !settings::load(&folders.config, false)
        .iter()
        .any(|url| url == STANDARD_LIBRARY)
    {
        return Err(
            "Add the standard library in StoreWiz before using the terminal picker.".into(),
        );
    }
    let fetched = jobs::read_library(&folders.cache, STANDARD_LIBRARY, false);
    if let Some(note) = fetched.note {
        if interactive || fetched.library.is_none() {
            return Err(format!("A fresh library is required. {note}").into());
        }
        eprintln!("{note}");
    }
    let index = fetched
        .library
        .ok_or("Could not read the standard library.")?;
    let apps = library::join([&index], |app| {
        (app.id != "com.batchrouter.storewiz" && app.id != "com.batchrouter.startwiz.setup")
            .then_some(false)
    });
    let target = library::current_target();
    let mut out = io::stdout().lock();
    if option == "--dry-run" {
        let selected = preview(&apps, &target, &names)?;
        review(&mut out, &selected)?;
        writeln!(out, "Preview only. Nothing was installed.")?;
        return Ok(());
    }
    writeln!(out, "StoreWiz | {target} | {STANDARD_LIBRARY}")?;
    for (index, app) in apps.iter().enumerate() {
        let stars = match app.stars {
            Some(1) => " | 1 star".to_owned(),
            Some(n) => format!(" | {n} stars"),
            None => String::new(),
        };
        let available = if app.package(&target).is_some() {
            ""
        } else {
            " | unavailable"
        };
        writeln!(
            out,
            "{:>2}. {} {}{stars}{available}  {}",
            index + 1,
            app.name,
            app.version,
            app.summary
        )?;
    }
    if !interactive {
        return Ok(());
    }
    if !apps.iter().any(|app| app.package(&target).is_some()) {
        return Err(format!("No apps are available for {target}.").into());
    }
    let choice = ask(
        &mut out,
        "Enter numbers (e.g. 1 3 5) or press Enter to cancel: ",
    )?;
    if choice.is_empty() || choice.eq_ignore_ascii_case("q") {
        writeln!(out, "Cancelled.")?;
        return Ok(());
    }
    let selected = pick(&apps, &target, &choice)?;
    review(&mut out, &selected)?;
    let engine = exewiz::find();
    if engine.is_none() {
        writeln!(
            out,
            "StoreWiz will set up the ExeWiz launcher for this account from {}.",
            setup::PAGE
        )?;
    }
    writeln!(
        out,
        "Apps run with your rights. Install only from publishers you trust."
    )?;
    if !approved(&ask(
        &mut out,
        "Install these apps? Type yes to continue: ",
    )?) {
        writeln!(out, "Cancelled.")?;
        return Ok(());
    }
    install(&folders, engine, &selected, &mut out)
}

fn approved(answer: &str) -> bool {
    answer.trim().eq_ignore_ascii_case("yes")
}

fn ask(out: &mut impl Write, question: &str) -> io::Result<String> {
    write!(out, "{question}")?;
    out.flush()?;
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    Ok(line.trim().to_owned())
}

type Choice<'a> = (&'a App, &'a Package);

fn pick<'a>(apps: &'a [App], target: &str, line: &str) -> CliResult<Vec<Choice<'a>>> {
    let mut selected = Vec::new();
    for number in line.split([',', ' ', '\t']).filter(|s| !s.is_empty()) {
        let app = number
            .parse::<usize>()
            .ok()
            .and_then(|n| n.checked_sub(1))
            .and_then(|i| apps.get(i))
            .ok_or("Choose numbers from the list.")?;
        add(&mut selected, app, target)?;
    }
    if selected.is_empty() {
        return Err("Choose at least one app.".into());
    }
    Ok(selected)
}

fn preview<'a>(apps: &'a [App], target: &str, names: &[String]) -> CliResult<Vec<Choice<'a>>> {
    let mut selected = Vec::new();
    if names.is_empty() {
        selected.extend(
            apps.iter()
                .filter_map(|app| Some((app, app.package(target)?))),
        );
    } else {
        for name in names {
            let app = apps
                .iter()
                .find(|app| app.id == name.as_str() || app.name.eq_ignore_ascii_case(name))
                .ok_or_else(|| format!("Unknown app {name:?}. Run storewiz --list."))?;
            add(&mut selected, app, target)?;
        }
    }
    if selected.is_empty() {
        return Err(format!("No apps are available for {target}.").into());
    }
    Ok(selected)
}

fn add<'a>(selected: &mut Vec<Choice<'a>>, app: &'a App, target: &str) -> CliResult<()> {
    let package = app
        .package(target)
        .ok_or_else(|| format!("{} is unavailable for {target}.", app.name))?;
    if !selected.iter().any(|(known, _)| known.id == app.id) {
        selected.push((app, package));
    }
    Ok(())
}

fn review(out: &mut impl Write, selected: &[Choice<'_>]) -> io::Result<()> {
    writeln!(out, "Review your selection from {STANDARD_LIBRARY}")?;
    for (app, package) in selected {
        writeln!(
            out,
            "\n{} {} ({}) by {}",
            app.name, app.version, app.id, app.publisher
        )?;
        writeln!(out, "{} bytes from {}", package.size, package.url)?;
    }
    writeln!(
        out,
        "Already installed apps will be skipped. Use the desktop store for updates."
    )
}

fn install(
    folders: &Folders,
    engine: Option<Ewiz>,
    selected: &[Choice<'_>],
    out: &mut impl Write,
) -> CliResult<()> {
    let engine = match engine {
        Some(engine) => engine,
        None => {
            writeln!(out, "Setting up ExeWiz...")?;
            writeln!(out, "{}", setup::from_command_line(&folders.cache)?)?;
            exewiz::find().ok_or("ExeWiz could not be found after setup.")?
        }
    };
    let mut failed = 0;
    for (app, package) in selected {
        if engine.list()?.iter().any(|item| item.info.id == app.id) {
            writeln!(out, "{} is already installed. Skipping.", app.name)?;
            continue;
        }
        writeln!(out, "Installing {} {}...", app.name, app.version)?;
        match install_one(folders, &engine, app, package, false) {
            Ok(()) => writeln!(out, "Installed {}.", app.name)?,
            Err(Failure::Message(problem)) => {
                failed += 1;
                writeln!(out, "{} failed. {problem}", app.name)?;
            }
            Err(Failure::Cancelled) => return Err("Installation cancelled.".into()),
        }
    }
    if failed > 0 {
        return Err(format!("{failed} of {} apps failed to install.", selected.len()).into());
    }
    Ok(())
}

fn install_one(
    folders: &Folders,
    engine: &Ewiz,
    app: &App,
    package: &Package,
    local: bool,
) -> Result<(), Failure> {
    let task = Task {
        id: app.id.clone(),
        action: Action::Install {
            package: package.clone(),
            version: app.version.clone(),
            from: app.from.clone(),
            replace: None,
        },
        control: Default::default(),
    };
    jobs::perform(&task, Some(engine), &folders.cache, local)?;
    settings::note_origin(
        &folders.config,
        &app.id,
        Some(Origin {
            library: app.from.clone(),
            version: app.version.to_string(),
        }),
    );
    Ok(())
}

#[cfg(test)]
mod tests;
