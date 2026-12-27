//! What the checking tool says about models: their content, the directions of their turrets, their instruments and colors.

use kazakiri_testing::glb::{self, Part};
use std::path::{Path, PathBuf};
use std::process::Command;

fn standard() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs").canonicalize().unwrap()
}

/// Exit code and everything that is printed.
fn run(packs: &Path, args: &[&str]) -> (i32, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_kazakiri-check")).arg(packs).args(args).output().unwrap();
    (output.status.code().unwrap(), format!("{}{}", String::from_utf8(output.stdout).unwrap(), String::from_utf8(output.stderr).unwrap()))
}

/// A pack with a file "craft.glb": a body with a panel before the seat, a lever, and a turret with a barrel on the roof.
fn pack(files: &[(&str, &str)]) -> tempfile::TempDir {
    let folder = tempfile::tempdir().unwrap();
    let write = |path: &str, content: &[u8]| {
        let path = folder.path().join("a").join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    };
    let part = |name, above, at, hinge, color, low, high| Part { name, above, at, hinge, color, boxes: vec![[low, high]] };
    write(
        "models/craft/craft.glb",
        &glb::file(&[
            part("body", None, [0.0; 3], None, 0x5a6470, [-0.5, 0.0, 0.0], [0.5, 1.0, 1.0]),
            part("lever", Some(0), [0.0, 0.5, 1.0], None, 0xc03020, [-0.02, 0.0, 0.05], [0.02, 0.3, 0.09]),
            part("turret", Some(0), [0.0, 2.0, 2.0], Some([0.0, 1.0, 0.0]), 0x5a6470, [-0.4, 0.0, -0.4], [0.4, 0.4, 0.4]),
            part("barrel", Some(2), [0.0, 0.2, -0.4], None, 0x202020, [-0.05, -0.05, -1.0], [0.05, 0.05, 0.0]),
            part("cupola", Some(2), [0.0, 0.4, 0.0], Some([0.0, 1.0, 0.0]), 0x202020, [-0.05, 0.0, -0.3], [0.05, 0.1, 0.1]),
        ]),
    );
    write("pack.toml", b"name = 'a'\nversion = '1'");
    for (path, text) in files {
        write(path, text.as_bytes());
    }
    folder
}

/// Problems of such a pack, with paths inside of it.
fn problems(files: &[(&str, &str)]) -> Vec<String> {
    let folder = pack(files);
    let root = format!("{}/a/", folder.path().display());
    let (_, text) = run(folder.path(), &[]);
    let mut lines: Vec<String> = text.lines().map(|l| l.replace('\\', "/").replace(&root, "")).collect();
    lines.pop();
    lines
}

const CRAFT: &str = "file = 'craft.glb'\nmounts.eye = { at = [0, 0.95, 1.8] }\n[mounts.gun]\nat = [0, 2.2, 0.6]\npart = 'barrel'\n[animations]\nturn = { parts = ['turret'], input = 'gun.azimuth', to = ['0rad', '-1rad'] }\nrise = { parts = ['barrel'], input = 'gun.elevation', to = ['0rad', '1rad'] }\n[instruments]\nleft = { type = 'attitude', at = [-0.3, 0.7, 1.003], size = '0.12m' }\nright = { type = 'attitude', at = [0.3, 0.7, 1.003], size = '0.12m' }";
const POST: &str = "name = 'Post'\nclass = 'structure'\nsignature = { front = '1m2', side = '1m2', rear = '1m2' }\nmodel = 'a:craft'\nmotion = { type = 'fixed', body = ['1m', '3m', '3m'] }\n[components.gun]\ntype = 'gun'\nmounts = ['gun']\nrange = '1km'\nrate = 9\nrounds = 90\nspeed = '900m/s'\ndamage = 1\nspread = '1deg'\nturret = { elevation = ['-5deg', '60deg'] }";

#[test]
fn turrets_have_to_turn_the_way_that_the_simulation_aims() {
    let with = |right: &str, wrong: &str| {
        assert_eq!(CRAFT.matches(right).count(), 1);
        problems(&[("models/craft/model.toml", &CRAFT.replace(right, wrong)), ("units/post.toml", POST)])
    };
    assert_eq!(with("'-1rad'", "'-1rad'"), Vec::<String>::new());
    assert_eq!(with("'-1rad'", "'1rad'"), ["models/craft/model.toml:7: animations.turn.to: when \"gun\" aims 29deg to the right, the part \"barrel\" points 29deg to the left; change the signs of both angles in \"to\""]);
    assert_eq!(with("'0rad', '1rad'", "'0rad', '-1rad'"), ["models/craft/model.toml:8: animations.rise.to: when \"gun\" aims 29deg up, the part \"barrel\" points 29deg down; change the signs of both angles in \"to\""]);
    // Only the turret has an upright hinge.
    let hinge = with("parts = ['turret'], input = 'gun.azimuth'", "parts = ['barrel'], input = 'gun.azimuth'");
    assert!(hinge.len() == 1 && hinge[0].ends_with("the extras of its node in the GLB file need a \"hinge_axis\" that is upright"), "{hinge:#?}");
    // A gun without a turret never turns the parts.
    let fixed = problems(&[("models/craft/model.toml", &CRAFT.replace("'-1rad'", "'1rad'")), ("units/post.toml", POST.rsplit_once('\n').unwrap().0)]);
    assert_eq!(fixed, Vec::<String>::new());
}

#[test]
fn parts_on_a_turret_must_not_turn_twice_with_it() {
    let post = format!("{POST}\n[components.roof_gun]\ntype = 'gun'\nmounts = ['roof_gun']\nrange = '1km'\nrate = 9\nrounds = 90\nspeed = '900m/s'\ndamage = 1\nspread = '1deg'\nturret = {{ base = 'gun', azimuth = ['-60deg', '60deg'] }}");
    let with = |animations: &str| {
        let model = CRAFT.replace("[animations]", &format!("[mounts.roof_gun]\nat = [0, 2.4, 1.7]\npart = 'cupola'\n[animations]\n{animations}"));
        problems(&[("models/craft/model.toml", &model), ("units/post.toml", &post)])
    };
    let own = "cupola = { parts = ['cupola'], input = 'roof_gun.azimuth', to = ['0rad', '-1rad'] }";
    assert_eq!(with(own), ["models/craft/model.toml:10: animations.cupola: when \"roof_gun\" turns with its base \"gun\" 29deg to the right, the part \"cupola\" points 57deg to the right, because the turret carries the part and the azimuth contains that of the base; add an animation of the part with input = \"gun.azimuth\" that turns it back"]);
    assert_eq!(with(&format!("{own}\nback = {{ parts = ['cupola'], input = 'gun.azimuth', to = ['0rad', '1rad'] }}")), Vec::<String>::new());
}

#[test]
fn instruments_have_to_be_visible() {
    let heir = |change: &str| problems(&[("models/craft/model.toml", CRAFT), ("models/own.toml", &format!("extends = 'a:craft'\n[instruments]\n{change}"))]);
    assert_eq!(heir("more = { type = 'attitude', at = [0.12, 0.65, 1.003], size = '0.1m' }"), Vec::<String>::new());
    let lever = heir("more = { type = 'attitude', at = [0, 0.7, 1.003], size = '0.1m' }");
    assert!(lever.len() == 1 && lever[0].starts_with("models/own.toml:3: instruments.more.at: seen from the mount \"eye\", the part \"lever\" covers its middle, "), "{lever:#?}");
    let sunk = heir("left.at = [-0.3, 0.7, 0.98]");
    assert!(sunk.len() == 1 && sunk[0].starts_with("models/own.toml:3: instruments.left.at: seen from the mount \"eye\", the part \"body\" covers all of it at [-0.293, 0.706, 1.000]"), "{sunk:#?}");
    let behind = heir("more = { type = 'attitude', at = [0, 0.7, 2.0], size = '0.1m' }");
    assert_eq!(behind, ["models/own.toml:3: instruments.more.at: the instrument lies 0.20m behind the mount \"eye\", so that the pilot would not see it; its third value must be below 1.80"]);
}

#[test]
fn overlaps_are_reported_where_the_heir_writes_them() {
    let heir = |change: &str| problems(&[("models/craft/model.toml", CRAFT), ("models/own.toml", &format!("extends = 'a:craft'\n[instruments]\n{change}"))]);
    // The inherited instrument that was there first grows, or moves, or a new one comes.
    assert_eq!(heir("left.size = '0.5m'\nleft.at = [-0.1, 0.7, 1.12]").len(), 0, "it hangs before the lever and the other one");
    assert_eq!(heir("left.at = [0.25, 0.7, 1.003]"), ["models/own.toml:3: instruments.left.at: the instrument overlaps with \"right\"; move one of them or make it smaller"]);
    assert_eq!(heir("right.size = '0.13m'\nnew = { type = 'attitude', at = [-0.25, 0.7, 1.003], size = '0.12m' }"), ["models/own.toml:4: instruments.new.at: the instrument overlaps with \"left\"; move one of them or make it smaller"]);
    // Among two entries of the parent, the later one is wrong.
    let parent = problems(&[("models/craft/model.toml", &CRAFT.replace("[0.3, 0.7", "[-0.25, 0.7")), ("models/own.toml", "extends = 'a:craft'")]);
    assert_eq!(parent, ["models/craft/model.toml:11: instruments.right.at: the instrument overlaps with \"left\"; move one of them or make it smaller"]);
}

#[test]
fn tints_have_to_be_colors_of_the_model() {
    let prop = |color: &str| problems(&[("models/craft/model.toml", CRAFT), ("props/hut.toml", &format!("name = 'Hut'\nmodel = 'a:craft'\n[tints]\nwalls = {{ color = '{color}', becomes = ['#ffffff'] }}"))]);
    assert_eq!(prop("#5a6470"), Vec::<String>::new());
    assert_eq!(prop("#5b6470"), Vec::<String>::new(), "nobody sees the difference");
    assert_eq!(prop("#d04020"), ["props/hut.toml:4: tints.walls.color: the model \"a:craft\" has no part with the color \"#d04020\"; the closest come first, known: #c03020, #5a6470, #202020"]);
}

#[test]
fn models_are_described() {
    let folder = pack(&[("models/craft/model.toml", CRAFT), ("models/plain.toml", "file = 'craft/craft.glb'")]);
    let (code, text) = run(folder.path(), &["--model", "a:craft"]);
    assert_eq!(code, 0);
    let lines: Vec<&str> = text.lines().collect();
    assert!(lines[0].starts_with("a:craft: ") && lines[0].ends_with("craft.glb"));
    assert_eq!(lines[1..10], ["parts, each one below the part that carries it:", "  body", "    lever", "    turret", "      barrel", "      cupola", "mounts:", "  eye = { at = [0, 0.95, 1.8], direction = [0, 0, -1] }", "  gun = { at = [0, 2.2, 0.6], direction = [0, 0, -1], part = \"barrel\" }"]);
    assert_eq!(lines[10], "colors with their share of the surface:");
    assert_eq!(lines[11..14].iter().map(|l| l.trim_start().split(' ').next().unwrap()).collect::<Vec<_>>(), ["#5a6470", "#202020", "#c03020"]);
    assert!(lines[14].starts_with("the pilot sees down to ") && lines[14].ends_with("deg below straight ahead"), "{}", lines[14]);
    assert_eq!(lines[15], "free places for instruments, with the largest width and height:");
    // Every place can be copied into the definition.
    let free: Vec<String> = lines[16..].iter().enumerate().map(|(i, l)| format!("free_{i} = {{ type = 'screen', {}, pages = ['map'] }}", l.trim())).collect();
    assert!(free.len() > 1, "{text}");
    assert_eq!(problems(&[("models/craft/model.toml", CRAFT), ("models/own.toml", &format!("extends = 'a:craft'\n[instruments]\n{}", free.join("\n")))]), Vec::<String>::new(), "{text}");

    let (_, plain) = run(folder.path(), &["--model", "a:plain"]);
    assert!(plain.contains("\n  body\n") && !plain.contains("free places"));
    let (code, text) = run(folder.path(), &["--model", "a:crafd"]);
    assert_eq!((code, text.trim()), (1, "error: there is no usable model \"a:crafd\"; did you mean \"a:craft\"?"));
}

/// On an approach the nose points above the way of the aircraft by the angle of attack, and the runway has to be visible there.
#[test]
fn standard_pilots_see_the_runway_during_an_approach() {
    let library = kazakiri_data::Library::load(&standard()).unwrap();
    let mut seats = 0;
    // Helicopters, which have no flaps, come down without raising the nose.
    for (id, entry) in library.models.iter().filter(|(_, m)| !m.value.instruments.is_empty() && m.value.animations.contains_key("flaps")) {
        let path = entry.folder.join(&entry.value.file);
        let outline = kazakiri_data::glb::outline(&path).unwrap();
        let faces = kazakiri_data::glb::faces(&path, &outline).unwrap();
        let down = kazakiri_data::panel::view_down(&entry.value, &outline, &faces).unwrap();
        assert!(down >= 10.0,"from the seat of {id} the view ends {down} degrees below straight ahead");
        seats += 1;
    }
    assert!(seats > 5);
}

#[test]
fn standard_cockpits_tell_their_free_places() {
    let (code, text) = run(&standard(), &["--model", "std:fighter"]);
    let (_, free) = text.split_once("free places").unwrap();
    assert!(code == 0 && free.lines().count() > 2 && text.contains("\n  eye = "), "{text}");
}
