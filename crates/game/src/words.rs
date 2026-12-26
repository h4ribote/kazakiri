//! Every text of the interface in both languages. Texts of missions and units come from the packs.

use bevy::prelude::Resource;
use kazakiri_data::unit::Class;
use kazakiri_data::unit::component::RadarRole;
use kazakiri_sim::event::{Refusal, Status};

#[derive(Resource)]
pub struct Words {
    pub missions: &'static str,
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
    pub fly_on: &'static str,
    pub panel_keys: &'static str,

    pub speed: &'static str,
    pub altitude: &'static str,
    pub power: &'static str,
    pub reheat: &'static str,
    pub fuel: &'static str,
    pub gear: &'static str,
    pub flaps: &'static str,
    pub brake: &'static str,

    pub stall: &'static str,
    pub pull_up: &'static str,
    pub no_fuel: &'static str,
    pub gear_up: &'static str,
    pub missile_warning: &'static str,
    pub lost: &'static str,

    pub radar: &'static str,
    pub jammer: &'static str,
    pub on: &'static str,
    pub off: &'static str,
    pub broken: &'static str,
    pub ready: &'static str,
    pub unsuitable: &'static str,
    pub target: &'static str,
    pub distance: &'static str,
    pub bearing: &'static str,
    pub closure: &'static str,
    pub north: &'static str,

    keys: &'static str,
    /// How to take off, with `{speed}` in place of the speed in knots.
    takeoff: &'static str,
    classes: [&'static str; 6],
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
            Class::Decoy => 5,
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

    /// Meaning of the keys, and the way to take off with an aircraft that lifts off at a speed in knots.
    pub fn help(&self, takeoff: Option<f64>) -> String {
        // The pilot only needs the speed to the nearest 5 knots.
        let speed = takeoff.map(|knots| (knots / 5.0).round() * 5.0);
        let way = speed.map(|s| format!("\n\n{}", self.takeoff.replace("{speed}", &format!("{s:.0}"))));
        format!("{}{}", self.keys, way.unwrap_or_default())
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
    fly_on: "このまま飛行を続ける",
    panel_keys: "上下: 選択   Enter: 決定",

    speed: "速度",
    altitude: "高度",
    power: "推力",
    reheat: "再燃焼",
    fuel: "燃料",
    gear: "脚",
    flaps: "フラップ",
    brake: "ブレーキ",

    stall: "失速",
    pull_up: "引き起こせ",
    no_fuel: "燃料切れ",
    gear_up: "脚を下ろせ",
    missile_warning: "ミサイル接近",
    lost: "機体を失った",

    radar: "レーダー",
    jammer: "電波妨害",
    on: "入",
    off: "切",
    broken: "故障",
    ready: "発射可能",
    unsuitable: "この目標には向かない",
    target: "攻撃目標",
    distance: "距離",
    bearing: "方位",
    closure: "接近",
    north: "北",

    keys: "\
マウス        操縦桿 (手前で機首上げ)
W S A D       機首下げ 上げ 左右の傾き
Q E           方向舵、地上では前輪
Shift Ctrl    推力 (100 % で押し直すと再燃焼)
G F B         脚、フラップ、ブレーキ
T             次の探知目標を選ぶ
Y 中ボタン    機首に最も近い目標を選ぶ
1 2 ... X     兵装を選ぶ
Space 左      発射
C J R         チャフ、電波妨害、レーダー
V ホイール    コックピット、機体との距離
右ボタン      見回す
Tab F3 F12    戦術表示、性能表示、画像を保存
H Esc         この説明、一時停止",
    takeoff: "離陸: F、Shift を押し続ける、{speed} kt で軽く引く",
    classes: ["航空機", "艦船", "車両", "施設", "ミサイル", "囮"],
    radars: ["捜索", "射撃管制", "誘導弾"],
    refusals: ["使えない", "残弾なし", "準備中", "故障", "目標未選択", "近すぎる", "遠すぎる"],
    statuses: ["", "未達成", "達成", "失敗"],
};

const ENGLISH: Words = Words {
    missions: "MISSIONS",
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
    fly_on: "Keep flying",
    panel_keys: "Up/Down: select   Enter: confirm",

    speed: "SPD",
    altitude: "ALT",
    power: "POWER",
    reheat: "REHEAT",
    fuel: "FUEL",
    gear: "GEAR",
    flaps: "FLAPS",
    brake: "BRAKE",

    stall: "STALL",
    pull_up: "PULL UP",
    no_fuel: "NO FUEL",
    gear_up: "GEAR",
    missile_warning: "MISSILE",
    lost: "AIRCRAFT LOST",

    radar: "RADAR",
    jammer: "JAMMER",
    on: "ON",
    off: "OFF",
    broken: "BROKEN",
    ready: "READY TO LAUNCH",
    unsuitable: "WRONG KIND OF TARGET",
    target: "TARGET",
    distance: "RANGE",
    bearing: "BEARING",
    closure: "CLOSURE",
    north: "N",

    keys: "\
Mouse         stick (pull for nose up)
W S A D       nose down, up, roll
Q E           rudder, nose wheel on the ground
Shift Ctrl    power (again at 100 %: reheat)
G F B         gear, flaps, brake
T             next contact
Y, middle     contact nearest to the nose
1 2 ... X     select weapon
Space, left   launch
C J R         chaff, jammer, radar
V, wheel      cockpit, distance to the aircraft
Right button  look around
Tab F3 F12    tactical display, speed, screenshot
H Esc         this help, pause",
    takeoff: "Takeoff: F, hold Shift, pull gently at {speed} kt",
    classes: ["AIRCRAFT", "SHIP", "VEHICLE", "STRUCTURE", "MISSILE", "DECOY"],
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
            assert!(words.help(Some(97.8)).lines().last().unwrap().contains("100 kt"));
            assert!(!words.help(None).contains("kt") && !words.help(Some(138.0)).contains('{'));
        }
        assert_eq!(Words::of("ja").keys.lines().count(), Words::of("en").keys.lines().count());
    }

    #[test]
    fn only_japanese_players_get_japanese() {
        assert_eq!((Words::of("ja").start, Words::of("en").start, Words::of("de").start), ("出撃", "Start", "Start"));
        for class in [Class::Aircraft, Class::Ship, Class::Vehicle, Class::Structure, Class::Missile, Class::Decoy] {
            assert!(Words::of("en").class(class).is_ascii());
        }
    }
}
