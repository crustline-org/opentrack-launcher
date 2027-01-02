//! Compatibility layers: programs that run a game on a system it was not made
//! for. The player brings the game. The launcher finds layers that the brand
//! describes, takes any other by its path, and downloads those for which the
//! brand names a source if the player wants that.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::choices::{Choices, Chosen};
use crate::downloads::Source;
use crate::game::join;

pub type Environment = BTreeMap<String, String>;

/// Stands among the arguments for those that follow from the choices.
const CHOICES: &str = "{choices}";

/// A layer that players may have, as the owner describes it in `brand.json`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Preset {
    pub name: String,
    /// A few words beside the name, such as the graphics cards it is for.
    #[serde(default)]
    pub note: String,
    /// Where its installer puts the program, for example `Example/example.exe`
    /// in the usual folders for programs.
    pub program: PathBuf,
    /// It has no installer and is only unpacked. The first folder of `program`
    /// is then the beginning of a name, so that `Example` also finds
    /// `Example-1.2`.
    #[serde(default)]
    pub unpacked: bool,
    /// A file that must be in its folder too, for programs that share a name.
    #[serde(default)]
    pub with: Option<PathBuf>,
    pub arguments: Vec<String>,
    #[serde(default)]
    pub environment: Environment,
    /// Like `environment`, but only for folders in `{home}` that are there.
    #[serde(default)]
    pub folders: BTreeMap<String, PathBuf>,
    /// What the player has chosen in the launcher of the layer.
    #[serde(default)]
    pub choices: Option<Choices>,
    /// The variable that names a folder with modules. With it, the layer loads
    /// the module of the server owner itself. Otherwise the launcher does.
    #[serde(default)]
    pub modules_variable: Option<String>,
    /// Instead of that: a folder of its own, from which the layer loads modules.
    #[serde(default)]
    pub modules_link: Option<ModulesLink>,
    /// Where the launcher can get it if the player agrees. Without it, the
    /// player installs the layer.
    #[serde(default)]
    pub download: Option<Source>,
    /// What the layer writes into `{home}`, such as saved games. A newer version that
    /// the launcher downloads gets a copy of it.
    #[serde(default)]
    pub keep: Vec<PathBuf>,
}

/// The starter of the owner has this folder lead to a module while the game runs.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModulesLink {
    /// As seen from `{home}`.
    pub folder: PathBuf,
    /// Takes the place of these variables of the layer while it loads a module.
    #[serde(default)]
    pub environment: Environment,
}

/// How a layer loads modules itself.
#[derive(Clone, Copy, Debug)]
pub enum Modules<'a> {
    /// From the folder that this variable names.
    Variable(&'a str),
    Link(&'a ModulesLink),
}

/// A layer on this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layer {
    pub program: PathBuf,
    /// The folder that stands for the first one of the preset.
    home: PathBuf,
    preset: Option<Preset>,
}

/// What the interface shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Shown {
    pub program: PathBuf,
    pub name: String,
    pub note: String,
    pub is_ready: bool,
    pub is_chosen: bool,
}

impl Layer {
    fn at(program: &Path, presets: &[Preset]) -> Self {
        let preset = presets.iter().find(|preset| preset.fits(program));
        Self {
            program: program.into(),
            home: match preset {
                Some(preset) => preset.home(program),
                None => program.parent().unwrap_or(Path::new("")).into(),
            },
            preset: preset.cloned(),
        }
    }

    pub fn name(&self) -> String {
        match &self.preset {
            Some(preset) => preset.name.clone(),
            None => {
                let name = self.program.file_stem().unwrap_or_default();
                name.to_string_lossy().into_owned()
            }
        }
    }

    pub fn show(&self, is_chosen: bool) -> Shown {
        let note = self.preset.as_ref().map(|preset| preset.note.clone());
        Shown {
            program: self.program.clone(),
            name: self.name(),
            note: note.unwrap_or_default(),
            is_ready: is_program(&self.program),
            is_chosen,
        }
    }

    /// `usual` is for a layer that the brand does not describe.
    pub fn arguments(&self, usual: &[String], game: &Path) -> Vec<OsString> {
        let preset = self.preset.as_ref();
        let arguments = preset.map_or(usual, |preset| &preset.arguments);
        let mut filled = Vec::new();
        for text in arguments {
            if text == CHOICES {
                filled.extend(self.chosen().arguments);
            } else {
                filled.push(self.fill(text, game));
            }
        }
        filled
    }

    /// `more` is what the module of the owner needs.
    pub fn environment(&self, more: &Environment, game: &Path) -> Vec<(String, OsString)> {
        let preset = self.preset.iter();
        let folders = preset.clone().flat_map(|preset| &preset.folders);
        let folders = folders.map(|(name, folder)| (name.clone(), join(&self.home, folder)));
        let folders = folders.filter(|(_, folder)| folder.is_dir());
        let variables = preset.flat_map(|preset| &preset.environment);
        variables
            .chain(more)
            .map(|(name, value)| (name.clone(), self.fill(value, game)))
            .chain(folders.map(|(name, folder)| (name, folder.into())))
            .chain(self.chosen().variables)
            .collect()
    }

    fn chosen(&self) -> Chosen {
        let preset = self.preset.as_ref();
        let choices = preset.and_then(|preset| preset.choices.as_ref());
        choices.map(Choices::of_this_computer).unwrap_or_default()
    }

    pub fn modules_variable(&self) -> Option<&str> {
        self.preset.as_ref()?.modules_variable.as_deref()
    }

    pub fn modules(&self) -> Option<Modules<'_>> {
        self.preset.as_ref()?.modules()
    }

    pub fn home(&self) -> &Path {
        &self.home
    }

    /// Puts paths into a text. Each argument stays one argument, whatever the
    /// path contains, because nothing goes through a shell.
    fn fill(&self, text: &str, game: &Path) -> OsString {
        let mut filled = OsString::new();
        let mut rest = text;
        while let Some(start) = rest.find('{') {
            let (before, after) = rest.split_at(start);
            filled.push(before);
            let known = [("{game}", game), ("{home}", &self.home)];
            match known.iter().find(|(name, _)| after.starts_with(name)) {
                Some((name, path)) => {
                    filled.push(path);
                    rest = &after[name.len()..];
                }
                None => {
                    filled.push("{");
                    rest = &after[1..];
                }
            }
        }
        filled.push(rest);
        filled
    }
}

impl Preset {
    pub fn modules(&self) -> Option<Modules<'_>> {
        let variable = self.modules_variable.as_deref().map(Modules::Variable);
        variable.or(self.modules_link.as_ref().map(Modules::Link))
    }

    pub fn fits(&self, program: &Path) -> bool {
        let same_name = match (self.program.file_name(), program.file_name()) {
            (Some(own), Some(other)) => own.eq_ignore_ascii_case(other),
            _ => false,
        };
        let with = self.with.as_ref();
        same_name && with.is_none_or(|file| self.home(program).join(file).is_file())
    }

    /// What to look for outside the usual folders. People unpack a layer into
    /// folders of any name.
    pub fn inner_path(&self) -> &Path {
        let mut parts = self.program.components();
        parts.next();
        let inner = parts.as_path();
        if inner.as_os_str().is_empty() {
            &self.program
        } else {
            inner
        }
    }

    fn home(&self, program: &Path) -> PathBuf {
        let depth = self.program.components().count().max(2) - 1;
        program.ancestors().nth(depth).unwrap_or(program).into()
    }

    /// Its programs in this folder.
    fn find_in(&self, folder: &Path) -> Vec<PathBuf> {
        if !self.unpacked {
            return vec![join(folder, &self.program)];
        }
        let mut parts = self.program.components();
        let Some(first) = parts.next() else {
            return Vec::new();
        };
        let (start, rest) = (first.as_os_str().to_string_lossy(), parts.as_path());
        let outer = folders_named(folder, &start);
        // An archive is often unpacked into a folder of the same name.
        let inner = outer.iter().flat_map(|outer| folders_named(outer, &start));
        let homes: Vec<_> = outer.iter().cloned().chain(inner).collect();
        homes.iter().map(|home| join(home, rest)).collect()
    }
}

/// The layers that were found, and then those that the player has added.
pub fn list(presets: &[Preset], places: &Places, added: &[PathBuf]) -> Vec<Layer> {
    let mut layers: Vec<Layer> = Vec::new();
    let mut add = |program: &Path| {
        if !layers.iter().any(|layer| layer.program == program) {
            layers.push(Layer::at(program, presets));
        }
    };
    for preset in presets {
        let unpacked = places.unpacked.iter().filter(|_| preset.unpacked);
        for folder in places.installed.iter().chain(unpacked) {
            for program in preset.find_in(folder) {
                if program.is_file() && preset.fits(&program) {
                    add(&program);
                }
            }
        }
    }
    for program in added {
        add(program);
    }
    layers
}

/// The choice of the player or, without one, the first layer that works.
/// `with_modules` prefers one that loads modules itself.
pub fn chosen<'a>(
    layers: &'a [Layer],
    choice: Option<&Path>,
    with_modules: bool,
) -> Option<&'a Layer> {
    if let Some(program) = choice {
        return layers.iter().find(|layer| layer.program == program);
    }
    let ready = layers.iter().filter(|layer| is_program(&layer.program));
    // A variable changes nothing in the folder of the layer, so it comes first.
    ready.min_by_key(|layer| match layer.modules() {
        _ if !with_modules => 0,
        Some(Modules::Variable(_)) => 0,
        Some(Modules::Link(_)) => 1,
        None => 2,
    })
}

/// Looks at the file without running it.
pub fn is_program(path: &Path) -> bool {
    if cfg!(windows) {
        use std::io::Read;
        let mut start = [0; 2];
        let read = fs::File::open(path).and_then(|mut file| file.read_exact(&mut start));
        read.is_ok() && start == *b"MZ"
    } else {
        path.is_file()
    }
}

/// Where layers can be.
#[derive(Default)]
pub struct Places {
    installed: Vec<PathBuf>,
    /// Where people unpack what they download.
    unpacked: Vec<PathBuf>,
}

impl Places {
    /// `program` is the folder of the launcher, `game` the one of the game.
    pub fn of_this_computer(program: &Path, game: Option<&Path>) -> Self {
        let variable = |name: &str| {
            let value = std::env::var_os(name).filter(|value| !value.is_empty());
            value.map(PathBuf::from)
        };
        let local = variable("LOCALAPPDATA");
        let programs = local.as_ref().map(|local| local.join("Programs"));
        let installed = [
            local,
            programs,
            variable("ProgramFiles"),
            variable("ProgramFiles(x86)"),
            Some(program.into()),
            program.parent().map(Into::into),
        ];
        let mut unpacked = Vec::new();
        if let Some(home) = variable(if cfg!(windows) { "USERPROFILE" } else { "HOME" }) {
            unpacked.extend(["Downloads", "Desktop", "Documents"].map(|name| home.join(name)));
            unpacked.push(home);
        }
        if let Some(game) = game {
            unpacked.push(game.into());
            unpacked.extend(game.parent().map(Into::into));
        }
        // The disks that are certainly in use. Asking for all of them could
        // wait long for one in the network.
        let known = unpacked.iter().map(PathBuf::as_path).chain([program]);
        let mut disks: Vec<PathBuf> = known
            .filter_map(|path| path.ancestors().last())
            .filter(|top| !top.as_os_str().is_empty())
            .map(Into::into)
            .collect();
        disks.sort();
        disks.dedup();
        unpacked.extend(disks.iter().map(|disk| disk.join("Games")));
        unpacked.extend(disks);
        Self {
            installed: installed.into_iter().flatten().collect(),
            unpacked,
        }
    }
}

fn folders_named(folder: &Path, start: &str) -> Vec<PathBuf> {
    let start = start.to_lowercase();
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    let mut found: Vec<_> = entries
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().to_lowercase();
            name.starts_with(&start)
        })
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    found.sort();
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preset(program: &str, unpacked: bool, with: Option<&str>) -> Preset {
        Preset {
            name: program.into(),
            note: String::new(),
            program: program.into(),
            unpacked,
            with: with.map(Into::into),
            arguments: ["run", "{game}", "--config={home}/a.toml", "{other}"]
                .map(Into::into)
                .into(),
            environment: BTreeMap::from([("LAYER_DATA".into(), "{home}/data".into())]),
            folders: ["dlss", "missing"]
                .map(|name| (name.to_uppercase(), name.into()))
                .into(),
            choices: None,
            modules_variable: None,
            modules_link: None,
            download: None,
            keep: Vec::new(),
        }
    }

    fn file(folder: &Path, name: &str) -> PathBuf {
        let path = folder.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "MZ").unwrap();
        path
    }

    #[test]
    fn layers_are_found_where_people_put_them() {
        let (installed, downloads) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let one = file(installed.path(), "One/one.exe");
        let two = file(downloads.path(), "two-1.2/Two/bin/two.exe");
        file(downloads.path(), "two-1.2/Two/version.json");
        // Shares the name of the program and has not the other file.
        file(downloads.path(), "two-old/bin/two.exe");
        // Not where an installer puts it.
        file(downloads.path(), "One/one.exe");
        let presets = [
            preset("One/one.exe", false, None),
            preset("Two/bin/two.exe", true, Some("version.json")),
        ];
        let places = Places {
            installed: vec![installed.path().into()],
            unpacked: vec![downloads.path().into()],
        };
        let own = file(downloads.path(), "mine/own.exe");
        let gone = downloads.path().join("gone.exe");
        let added = [own.clone(), one.clone(), gone.clone()];
        let layers = list(&presets, &places, &added);
        let programs: Vec<_> = layers.iter().map(|layer| layer.program.clone()).collect();
        assert_eq!(programs, [one.clone(), two, own.clone(), gone.clone()]);
        assert_eq!(layers[2].name(), "own");

        assert_eq!(chosen(&layers, None, false).unwrap().program, one);
        assert_eq!(chosen(&layers, Some(&own), true).unwrap().program, own);
        assert!(
            !chosen(&layers, Some(&gone), false)
                .unwrap()
                .show(true)
                .is_ready
        );
        // One that loads modules, and best by a variable, wherever they were found.
        let mut layers = layers;
        let link = ModulesLink {
            folder: "mods".into(),
            environment: Environment::new(),
        };
        layers[1].preset.as_mut().unwrap().modules_link = Some(link);
        let linked = layers[1].program.clone();
        assert_eq!(chosen(&layers, None, true).unwrap().program, linked);
        assert_eq!(chosen(&layers, None, false).unwrap().program, one);
        let mut last = layers[0].clone();
        last.program = own.clone();
        last.preset.as_mut().unwrap().modules_variable = Some("MODS".into());
        layers[2] = last;
        assert_eq!(chosen(&layers, None, true).unwrap().program, own);
        // A choice that has disappeared is not silently replaced.
        assert!(chosen(&layers, Some(Path::new("other.exe")), false).is_none());
    }

    #[test]
    fn paths_are_put_into_arguments_whole() {
        let folder = tempfile::tempdir().unwrap();
        let program = file(folder.path(), "One/one.exe");
        file(folder.path(), "One/dlss/file");
        let layer = Layer::at(&program, &[preset("One/one.exe", false, None)]);
        let home = folder.path().join("One");
        let game = Path::new("My {home} games/a \"b\".exe");
        let config = format!("--config={}/a.toml", home.display());
        let expected = [
            "run".as_ref(),
            game.as_os_str(),
            config.as_ref(),
            "{other}".as_ref(),
        ];
        assert_eq!(layer.arguments(&[], game), expected);
        let data: OsString = format!("{}/data", home.display()).into();
        assert_eq!(
            layer.environment(&Environment::new(), game),
            [
                ("LAYER_DATA".into(), data),
                ("DLSS".into(), home.join("dlss").into())
            ]
        );
    }
}
