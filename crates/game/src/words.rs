//! Every text of the interface in both languages. Texts of missions and units come from the packs.

use crate::hud::hits::Hit;
use crate::hud::{Danger, Hindrance};
use crate::pilot::{Handling, TELEGRAPH, notch};
use bevy::prelude::Resource;
use kazakiri_data::unit::component::RadarRole;
use kazakiri_data::unit::{Class, Component};
use kazakiri_sim::Defence;
use kazakiri_sim::event::{Refusal, Status};

#[derive(Resource)]
pub struct Words {
    pub missions: &'static str,
    pub awaited: &'static str,
    pub awaited_note: &'static str,
    pub unplayable: &'static str,
    pub unplayable_note: &'static str,
    pub problems: &'static str,
    pub problem_note: &'static str,
    pub problem_keys: &'static str,
    pub back: &'static str,
    pub map: &'static str,
    pub pack: &'static str,
    pub start: &'static str,
    pub quit: &'static str,
    pub menu_keys: &'static str,
    pub loading: &'static str,
    pub loading_keys: &'static str,
    pub paused: &'static str,
    pub resume: &'static str,
    pub restart: &'static str,
    pub to_list: &'static str,
    pub success: &'static str,
    pub failure: &'static str,
    pub objectives: &'static str,
    pub optional: &'static str,
    pub duration: &'static str,
    pub retry: &'static str,
    pub go_on: &'static str,
    pub panel_keys: &'static str,

    pub speed: &'static str,
    pub power: &'static str,
    pub reheat: &'static str,
    pub fuel: &'static str,
    pub gear: &'static str,
    pub flaps: &'static str,
    pub brake: &'static str,
    pub heading: &'static str,
    pub engine: &'static str,
    pub rudder: &'static str,
    pub defence: &'static str,
    /// Course of time.
    pub time: &'static str,

    pub stall: &'static str,
    pub pull_up: &'static str,
    pub no_fuel: &'static str,
    pub gear_up: &'static str,
    pub missile_warning: &'static str,
    /// Stands before the distance.
    pub shoal: &'static str,
    pub aground: &'static str,
    /// A missile comes from where no launcher against it reaches; `{angle}` stands for the turn in degrees.
    pub turn_left: &'static str,
    pub turn_right: &'static str,
    /// The own unit is hit, and the same with a great loss.
    pub struck: &'static str,
    pub heavy_damage: &'static str,
    /// Direction as an hour of the clock, which stands for `{hour}`, and what is added when it lies above or below.
    clock: &'static str,
    above: &'static str,
    under: &'static str,
    /// The automatic pilot flies until the stick is moved.
    pub held: &'static str,
    pub next_unit: &'static str,
    pub no_seat: &'static str,
    /// Another unit of the own side is lost, whose name stands before.
    pub fallen: &'static str,

    pub radar: &'static str,
    pub jammer: &'static str,
    pub on: &'static str,
    pub off: &'static str,
    pub broken: &'static str,
    pub ready: &'static str,
    /// The same for guns and cannons.
    pub ready_to_fire: &'static str,
    pub unsuitable: &'static str,
    pub reloading: &'static str,
    pub turning: &'static str,
    /// The turret does not reach the direction.
    pub outside: &'static str,
    /// Land or a building lies on the way to the target.
    pub blocked: &'static str,
    pub target: &'static str,
    pub distance: &'static str,
    pub bearing: &'static str,
    pub closure: &'static str,
    pub north: &'static str,

    /// Meaning of the keys, the own body and its loss, in an aircraft, on a ship and in a vehicle. The line `{systems}` stands for the keys of decoys, jammer and radar, and `{panel}` for those of the instruments.
    keys: [&'static str; 3],
    panel: &'static str,
    systems: [&'static str; 3],
    between: &'static str,
    /// Effects of the own shots.
    hits: [&'static str; 3],
    hulls: [&'static str; 3],
    losses: [&'static str; 3],
    /// How to take off, with `{speed}` in place of the speed in knots.
    takeoff: &'static str,
    /// Settings of the engine telegraph.
    orders: [&'static str; TELEGRAPH.len()],
    defences: [&'static str; 3],
    /// Components that have no key.
    components: [&'static str; 7],
    classes: [&'static str; 7],
    radars: [&'static str; 3],
    refusals: [&'static str; 7],
    statuses: [&'static str; 4],
}

impl Words {
    /// Japanese for its language code and English for every other.
    pub fn of(language: &str) -> Words {
        if language == "ja" { JAPANESE } else { ENGLISH }
    }

    pub fn class(&self, class: Class) -> &'static str {
        self.classes[match class {
            Class::Aircraft => 0,
            Class::Ship => 1,
            Class::Vehicle => 2,
            Class::Structure => 3,
            Class::Missile => 4,
            Class::Shell => 5,
            Class::Decoy => 6,
        }]
    }

    pub fn radar(&self, role: RadarRole) -> &'static str {
        self.radars[match role {
            RadarRole::Search => 0,
            RadarRole::Fire => 1,
            RadarRole::Seeker => 2,
        }]
    }

    pub fn refusal(&self, reason: Refusal) -> &'static str {
        self.refusals[match reason {
            Refusal::Unknown => 0,
            Refusal::Empty => 1,
            Refusal::NotReady => 2,
            Refusal::Broken => 3,
            Refusal::NoTarget => 4,
            Refusal::TooClose => 5,
            Refusal::TooFar => 6,
        }]
    }

    pub fn hindrance(&self, hindrance: Hindrance) -> &'static str {
        match hindrance {
            Hindrance::Unsuitable => self.unsuitable,
            Hindrance::Blocked => self.blocked,
            Hindrance::Loading => self.reloading,
            Hindrance::Outside => self.outside,
            Hindrance::Turning => self.turning,
            Hindrance::Refused(reason) => self.refusal(reason),
        }
    }

    pub fn danger(&self, danger: Danger) -> &'static str {
        match danger {
            Danger::PullUp => self.pull_up,
            Danger::Stall => self.stall,
            Danger::NoFuel => self.no_fuel,
            Danger::GearUp => self.gear_up,
        }
    }

    pub fn hit(&self, hit: Hit) -> &'static str {
        self.hits[match hit {
            Hit::Little => 0,
            Hit::Full => 1,
            Hit::Kill => 2,
        }]
    }

    /// Direction as an hour of the clock, and whether it lies steeply above or below.
    pub fn clock(&self, hour: u32, above: Option<bool>) -> String {
        let side = above.map_or("", |a| if a { self.above } else { self.under });
        self.clock.replace("{hour}", &hour.to_string()) + side
    }

    /// Meaning of the keys, as far as the unit has decoys, a jammer and a radar, and instruments, and the way to take off with an aircraft that lifts off at a speed in knots.
    pub fn help(&self, handling: Handling, systems: [bool; 3], instruments: bool, takeoff: Option<f64>) -> String {
        let present = |all: [&'static str; 3], between: &str| all.into_iter().zip(systems).filter(|(_, p)| *p).map(|(t, _)| t).collect::<Vec<_>>().join(between);
        let line = if systems.contains(&true) { format!("{:<14}{}\n", present(["C", "J", "R"], " "), present(self.systems, self.between)) } else { String::new() };
        let panel = if instruments { format!("{}\n", self.panel) } else { String::new() };
        let keys = self.keys[handling as usize].replace("{systems}\n", &line).replace("{panel}\n", &panel);
        // The pilot only needs the speed to the nearest 5 knots.
        let speed = takeoff.map(|knots| (knots / 5.0).round() * 5.0);
        let way = speed.map(|s| format!("\n\n{}", self.takeoff.replace("{speed}", &format!("{s:.0}"))));
        format!("{keys}{}", way.unwrap_or_default())
    }

    pub fn hull(&self, handling: Handling) -> &'static str {
        self.hulls[handling as usize]
    }

    pub fn lost(&self, handling: Handling) -> &'static str {
        self.losses[handling as usize]
    }

    /// Order of the engine telegraph for a share of the highest speed.
    pub fn telegraph(&self, throttle: f64) -> &'static str {
        self.orders[notch(throttle)]
    }

    pub fn defends(&self, defence: Defence) -> &'static str {
        self.defences[match defence {
            Defence::Free => 0,
            Defence::Target => 1,
            Defence::Hold => 2,
        }]
    }

    /// General name of a component.
    pub fn component(&self, component: &Component) -> &'static str {
        match component {
            Component::Radar(_) => self.radar,
            Component::Jammer(_) => self.jammer,
            Component::Launcher(_) => self.components[0],
            Component::Gun(_) => self.components[1],
            Component::Optic(_) => self.components[2],
            Component::Warning(_) => self.components[3],
            Component::Datalink(_) => self.components[4],
            Component::FireControl(_) => self.components[5],
            Component::Warhead(_) => self.components[6],
        }
    }

    pub fn status(&self, status: Status) -> &'static str {
        self.statuses[match status {
            Status::Hidden => 0,
            Status::Open => 1,
            Status::Complete => 2,
            Status::Failed => 3,
        }]
    }
}

const JAPANESE: Words = Words {
    missions: "ミッション",
    awaited: "確認中",
    awaited_note: "マップを確認している。終わると出撃できる。",
    unplayable: "誤りがあるため開始できない",
    unplayable_note: "このミッションには誤りがあり、開始できない。理由は「問題」に書いてある。",
    problems: "問題",
    problem_note: "パックか設定に誤りがある。関係するもの以外はそのまま遊べる。",
    problem_keys: "上下、ホイール: 動かす   Enter、Esc: 戻る",
    back: "戻る",
    map: "マップ",
    pack: "パック",
    start: "出撃",
    quit: "終了",
    menu_keys: "上下: 選択   左右: ボタン   Enter: 決定",
    loading: "準備中",
    loading_keys: "Esc: ミッション一覧へ戻る",
    paused: "一時停止",
    resume: "続ける",
    restart: "最初からやり直す",
    to_list: "ミッション一覧へ戻る",
    success: "任務成功",
    failure: "任務失敗",
    objectives: "目標",
    optional: "任意",
    duration: "経過時間",
    retry: "もう一度",
    go_on: "このまま続ける",
    panel_keys: "上下: 選択   Enter: 決定",

    speed: "速度",
    power: "推力",
    reheat: "再燃焼",
    fuel: "燃料",
    gear: "脚",
    flaps: "フラップ",
    brake: "ブレーキ",
    heading: "針路",
    engine: "機関",
    rudder: "舵",
    defence: "自動防御",
    time: "時間",

    stall: "失速",
    pull_up: "引き起こせ",
    no_fuel: "燃料切れ",
    gear_up: "脚を下ろせ",
    missile_warning: "ミサイル接近",
    shoal: "浅瀬まで",
    aground: "座礁",
    turn_left: "対空ミサイルの死角: 左へ {angle} 度回頭",
    turn_right: "対空ミサイルの死角: 右へ {angle} 度回頭",
    struck: "被弾",
    heavy_damage: "大きな損傷",
    clock: "{hour} 時の方向",
    above: "、上",
    under: "、下",
    held: "自動操縦で水平飛行中   操縦桿を動かすと交代",
    next_unit: "N: 次のユニットに移る",
    no_seat: "ほかに移れるユニットはない",
    fallen: "失われた",

    radar: "レーダー",
    jammer: "電波妨害",
    on: "入",
    off: "切",
    broken: "故障",
    ready: "発射可能",
    ready_to_fire: "射撃可能",
    unsuitable: "この目標には向かない",
    reloading: "装填中",
    turning: "旋回中",
    outside: "射界の外",
    blocked: "手前で遮られる",
    target: "攻撃目標",
    distance: "距離",
    bearing: "方位",
    closure: "接近",
    north: "北",

    keys: [
        "\
マウス        操縦桿 (手前で機首上げ)
W S A D       機首下げ 上げ 左右の傾き
Q E           方向舵、地上では前輪
Shift Ctrl    推力 (100 % で押し直すと再燃焼)
G F B         脚、フラップ、ブレーキ
T             次の探知目標を選ぶ
Y 中ボタン    機首に最も近い目標を選ぶ
1 2 ... X     兵装を選ぶ
Space 左      発射
{systems}
V 右 ホイール コックピット、見回す、距離か拡大
{panel}
N , .         次のユニットに移る、時間の加速
Tab F3 F12    戦術表示、性能表示、画像を保存
H Esc         この説明、一時停止",
        "\
W S           機関の段階を上げる、下げる
A D           舵 (離すと中央に戻る)
マウス        見回す。砲は画面の中央を狙う
Space 左      発射 (砲は押している間続く)
右ボタン      照準器で拡大 (ホイールで倍率)
B             自動防御: 自由、指示目標、停止
T             次の探知目標を選ぶ
Y 中ボタン    中央の目標を選ぶ、もう一度で解除
1 2 ... X     兵装を選ぶ
{systems}
V ホイール    艦橋からの視点、艦との距離
N , .         次のユニットに移る、時間の加速
Tab F3 F12    戦術表示、性能表示、画像を保存
H Esc         この説明、一時停止",
        "\
W S           前進、後退
A D           左右に曲がる
B             ブレーキ
マウス        見回す。砲は画面の中央を狙う
Space 左      発射 (砲は押している間続く)
右ボタン      照準器で拡大 (ホイールで倍率)
T             次の探知目標を選ぶ
Y 中ボタン    中央の目標を選ぶ、もう一度で解除
1 2 ... X     兵装を選ぶ
{systems}
V ホイール    車長の視点、車両との距離
N , .         次のユニットに移る、時間の加速
Tab F3 F12    戦術表示、性能表示、画像を保存
H Esc         この説明、一時停止",
    ],
    panel: "Z M           計器盤に寄る、画面のページを替える",
    systems: ["チャフなどの囮", "電波妨害", "レーダー"],
    between: "、",
    hits: ["効果は小さい", "命中", "撃破"],
    hulls: ["機体", "船体", "車体"],
    losses: ["機体を失った", "艦を失った", "車両を失った"],
    takeoff: "離陸: F、Shift を押し続ける、{speed} kt で軽く引く",
    orders: ["後進全速", "後進半速", "停止", "微速", "半速", "原速", "強速", "最大"],
    defences: ["自由", "指示目標のみ", "停止"],
    components: ["発射装置", "機関砲", "光学照準", "警報装置", "データリンク", "射撃管制", "弾頭"],
    classes: ["航空機", "艦船", "車両", "施設", "ミサイル", "砲弾", "囮"],
    radars: ["捜索", "射撃管制", "誘導弾"],
    refusals: ["使えない", "残弾なし", "準備中", "故障", "目標未選択", "近すぎる", "遠すぎる"],
    statuses: ["", "未達成", "達成", "失敗"],
};

const ENGLISH: Words = Words {
    missions: "MISSIONS",
    awaited: "being checked",
    awaited_note: "The map is being checked. After that the mission can be started.",
    unplayable: "cannot be started because of mistakes",
    unplayable_note: "This mission has mistakes and cannot be started. The page \"Problems\" tells the reasons.",
    problems: "Problems",
    problem_note: "There are mistakes in the packs or the settings. Everything that they do not concern can be played.",
    problem_keys: "Up/Down, wheel: move   Enter, Esc: back",
    back: "Back",
    map: "Map",
    pack: "Pack",
    start: "Start",
    quit: "Quit",
    menu_keys: "Up/Down: select   Left/Right: button   Enter: confirm",
    loading: "LOADING",
    loading_keys: "Esc: back to the list",
    paused: "PAUSED",
    resume: "Continue",
    restart: "Restart",
    to_list: "Back to the list",
    success: "MISSION ACCOMPLISHED",
    failure: "MISSION FAILED",
    objectives: "Objectives",
    optional: "optional",
    duration: "Time",
    retry: "Try again",
    go_on: "Go on",
    panel_keys: "Up/Down: select   Enter: confirm",

    speed: "SPD",
    power: "POWER",
    reheat: "REHEAT",
    fuel: "FUEL",
    gear: "GEAR",
    flaps: "FLAPS",
    brake: "BRAKE",
    heading: "HDG",
    engine: "ENGINE",
    rudder: "RUDDER",
    defence: "DEFENCE",
    time: "TIME",

    stall: "STALL",
    pull_up: "PULL UP",
    no_fuel: "NO FUEL",
    gear_up: "GEAR",
    missile_warning: "MISSILE",
    shoal: "SHALLOWS IN",
    aground: "AGROUND",
    turn_left: "SAM BLIND SECTOR: TURN LEFT {angle} DEG",
    turn_right: "SAM BLIND SECTOR: TURN RIGHT {angle} DEG",
    struck: "TAKING HITS",
    heavy_damage: "HEAVY DAMAGE",
    clock: "{hour} O'CLOCK",
    above: " HIGH",
    under: " LOW",
    held: "AUTOPILOT HOLDS LEVEL   move the stick to take over",
    next_unit: "N: take over the next unit",
    no_seat: "There is no other unit to take over",
    fallen: "has been lost",

    radar: "RADAR",
    jammer: "JAMMER",
    on: "ON",
    off: "OFF",
    broken: "BROKEN",
    ready: "READY TO LAUNCH",
    ready_to_fire: "READY TO FIRE",
    unsuitable: "WRONG KIND OF TARGET",
    reloading: "LOADING",
    turning: "TURNING",
    outside: "OUTSIDE THE ARC",
    blocked: "NO CLEAR SHOT",
    target: "TARGET",
    distance: "RANGE",
    bearing: "BEARING",
    closure: "CLOSURE",
    north: "N",

    keys: [
        "\
Mouse         stick (pull for nose up)
W S A D       nose down, up, roll
Q E           rudder, nose wheel on the ground
Shift Ctrl    power (again at 100 %: reheat)
G F B         gear, flaps, brake
T             next contact
Y, middle     contact nearest to the nose
1 2 ... X     select weapon
Space, left   launch
{systems}
V right wheel cockpit, look around, distance or zoom
{panel}
N , .         next unit, speed of time
Tab F3 F12    tactical display, speed, screenshot
H Esc         this help, pause",
        "\
W S           engine telegraph up, down
A D           rudder (returns to the middle)
Mouse         look; guns aim at the middle
Space, left   fire (guns go on while held)
Right button  magnify (wheel: strength)
B             defence: free, target only, hold
T             next contact
Y, middle     contact in the middle, again: none
1 2 ... X     select weapon
{systems}
V, wheel      bridge, distance to the ship
N , .         next unit, speed of time
Tab F3 F12    tactical display, speed, screenshot
H Esc         this help, pause",
        "\
W S           drive forward, backward
A D           turn left, right
B             brake
Mouse         look; guns aim at the middle
Space, left   fire (guns go on while held)
Right button  magnify (wheel: strength)
T             next contact
Y, middle     contact in the middle, again: none
1 2 ... X     select weapon
{systems}
V, wheel      commander's view, distance
N , .         next unit, speed of time
Tab F3 F12    tactical display, speed, screenshot
H Esc         this help, pause",
    ],
    panel: "Z M           lean to the panel, turn the page of a screen",
    systems: ["decoys", "jammer", "radar"],
    between: ", ",
    hits: ["LITTLE EFFECT", "HIT", "DESTROYED"],
    hulls: ["HULL", "HULL", "HULL"],
    losses: ["AIRCRAFT LOST", "SHIP LOST", "VEHICLE LOST"],
    takeoff: "Takeoff: F, hold Shift, pull gently at {speed} kt",
    orders: ["FULL ASTERN", "HALF ASTERN", "STOP", "SLOW", "HALF", "STANDARD", "FULL", "FLANK"],
    defences: ["FREE", "TARGET ONLY", "HOLD"],
    components: ["LAUNCHER", "GUN", "SIGHT", "WARNING RECEIVER", "DATALINK", "FIRE CONTROL", "WARHEAD"],
    classes: ["AIRCRAFT", "SHIP", "VEHICLE", "STRUCTURE", "MISSILE", "SHELL", "DECOY"],
    radars: ["SEARCH", "FIRE CONTROL", "SEEKER"],
    refusals: ["NOT AVAILABLE", "EMPTY", "NOT READY", "BROKEN", "NO TARGET", "TOO CLOSE", "TOO FAR"],
    statuses: ["", "open", "complete", "failed"],
};

/// Distance with a precision that fits its size.
pub fn distance(metres: f64) -> String {
    match metres {
        m if m < 999.5 => format!("{m:.0} m"),
        m if m < 99_950.0 => format!("{:.1} km", m / 1000.0),
        m => format!("{:.0} km", m / 1000.0),
    }
}

/// Bearing from 000 to 359, from a vector in world axes.
pub fn bearing(direction: kazakiri_sim::glam::DVec3) -> String {
    format!("{:03.0}", degrees(direction).round() % 360.0)
}

/// Clockwise angle from north in degrees, from 0 to 360.
pub fn degrees(direction: kazakiri_sim::glam::DVec3) -> f64 {
    direction.x.atan2(-direction.z).to_degrees().rem_euclid(360.0)
}

/// Minutes and seconds.
pub fn duration(seconds: f64) -> String {
    let whole = seconds.max(0.0) as u64;
    format!("{}:{:02}", whole / 60, whole % 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kazakiri_sim::glam::DVec3;

    #[test]
    fn distances_change_their_unit_without_a_jump() {
        let shown: Vec<String> = [0.4, 999.4, 999.6, 23_440.0, 99_949.0, 99_951.0].map(distance).into();
        assert_eq!(shown, ["0 m", "999 m", "1.0 km", "23.4 km", "99.9 km", "100 km"]);
    }

    #[test]
    fn bearings_wrap_at_north() {
        assert_eq!(bearing(DVec3::NEG_Z), "000");
        assert_eq!(bearing(DVec3::new(-0.001, 0.0, -1.0)), "000");
        assert_eq!(bearing(DVec3::X), "090");
        assert_eq!(bearing(DVec3::new(-0.1, 0.5, -1.0)), "354");
    }

    #[test]
    fn durations_have_two_digits_for_seconds() {
        assert_eq!((duration(5.9), duration(754.2)), ("0:05".into(), "12:34".into()));
    }

    #[test]
    fn help_names_the_speed_of_the_aircraft() {
        for language in ["ja", "en"] {
            let words = Words::of(language);
            let help = |takeoff| words.help(Handling::Aircraft, [true; 3], true, takeoff);
            assert!(help(Some(97.8)).lines().last().unwrap().contains("100 kt"));
            assert!(!help(None).contains("kt") && !help(Some(138.0)).contains('{'));
        }
    }

    #[test]
    fn both_languages_explain_the_same_keys() {
        for handling in [Handling::Aircraft, Handling::Ship, Handling::Vehicle] {
            let keys = |language: &str| Words::of(language).help(handling, [true; 3], true, None).lines().map(|l| l.split_whitespace().next().unwrap().trim_end_matches(',').to_string()).collect::<Vec<_>>();
            let same = |(ja, en): (&String, &String)| ja == en || !ja.is_ascii();
            let (ja, en) = (keys("ja"), keys("en"));
            assert!(ja.len() == en.len() && ja.iter().zip(&en).all(same), "{ja:?} {en:?}");
        }
    }

    #[test]
    fn help_lists_only_what_a_unit_has() {
        let line = |systems| Words::of("en").help(Handling::Vehicle, systems, false, None).lines().find(|l| l.contains("decoys") || l.contains("radar")).map(|l| l.to_string());
        assert_eq!(line([true, true, true]).unwrap(), "C J R         decoys, jammer, radar");
        assert_eq!(line([false, false, true]).unwrap(), "R             radar");
        assert_eq!(line([false; 3]), None);
        assert!(!Words::of("ja").help(Handling::Vehicle, [false; 3], false, None).contains('{'));
        let panel = |instruments| Words::of("en").help(Handling::Aircraft, [true; 3], instruments, None);
        assert!(panel(true).contains("Z M  ") && !panel(false).contains("Z M  ") && !panel(false).contains('{'));
    }

    #[test]
    fn every_setting_of_the_telegraph_has_a_name() {
        let words = Words::of("en");
        let names: Vec<_> = TELEGRAPH.iter().map(|t| words.telegraph(*t)).collect();
        assert_eq!(names, words.orders);
        assert_eq!((words.telegraph(0.05), words.telegraph(-0.3)), ("STOP", "HALF ASTERN"));
    }

    #[test]
    fn only_japanese_players_get_japanese() {
        assert_eq!((Words::of("ja").start, Words::of("en").start, Words::of("de").start), ("出撃", "Start", "Start"));
        for class in [Class::Aircraft, Class::Ship, Class::Vehicle, Class::Structure, Class::Missile, Class::Shell, Class::Decoy] {
            assert!(Words::of("en").class(class).is_ascii());
        }
    }
}
