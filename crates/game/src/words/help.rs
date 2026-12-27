//! Meaning of the keys for every kind of controls.

use super::Words;
use crate::hands::Handling;

/// The keys of an aircraft in both languages. In every such text, the line `{systems}` stands for the keys of decoys, jammer and radar, and `{panel}` for those of the instruments.
const AIRCRAFT: [&str; 2] = [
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
Tab F3 F12    地図、性能表示、画像を保存
H Esc         この説明、一時停止",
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
Tab F3 F12    map, frame rate, screenshot
H Esc         this help, pause",
];

const SHIP: [&str; 2] = [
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
Tab F3 F12    地図、性能表示、画像を保存
H Esc         この説明、一時停止",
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
Tab F3 F12    map, frame rate, screenshot
H Esc         this help, pause",
];

const VEHICLE: [&str; 2] = [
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
Tab F3 F12    地図で目標や場所を選ぶ、性能、画像
H Esc         この説明、一時停止",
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
Tab F3 F12    map, frame rate, screenshot
H Esc         this help, pause",
];

/// Keys of the large map. In an aircraft the mouse is the stick.
const MAP: [&str; 2] = [
    "左 Enter: 目標か場所を選ぶ   右 BackSpace: 解除\n矢印: カーソル   ホイール PgUp PgDn: 拡大   Home: 自分   Tab: 閉じる",
    "Left, Enter: choose target or place   Right, Backspace: clear\nArrows: cursor   Wheel, PgUp, PgDn: zoom   Home: own unit   Tab: close",
];
const MAP_IN_THE_AIR: [&str; 2] = [
    "右 + マウス 矢印: カーソル   左 Enter: 目標か場所を選ぶ\nBackSpace: 解除   ホイール PgUp PgDn: 拡大   Home: 自分   Tab: 閉じる",
    "Right + mouse, arrows: cursor   Left, Enter: choose target or place\nBackspace: clear   Wheel, PgUp, PgDn: zoom   Home: own unit   Tab: close",
];
const PANEL: [&str; 2] = ["Z M           計器盤に寄る、画面のページを替える", "Z M           lean to the panel, turn the page of a screen"];
/// Number of the keys that only some units need.
pub const SPECIAL_KEYS: usize = SYSTEMS.len();
/// Systems that not every unit has, with their keys.
const SYSTEMS: [(&str, [&str; 2]); 4] = [
    ("G", ["展開と撤収", "set up, pack"]),
    ("C", ["チャフなどの囮", "decoys"]),
    ("J", ["電波妨害", "jammer"]),
    ("R", ["レーダー", "radar"]),
];
const BETWEEN: [&str; 2] = ["、", ", "];
/// How to take off, with `{speed}` in place of the speed in knots.
const TAKEOFF: [&str; 2] = ["離陸: F、Shift を押し続ける、{speed} kt で軽く引く", "Takeoff: F, hold Shift, pull gently at {speed} kt"];

impl Words {
    /// Meaning of the keys while the large map is open.
    pub fn map_keys(&self, handling: Handling) -> &'static str {
        self.pick(if handling == Handling::Aircraft { MAP_IN_THE_AIR } else { MAP })
    }

    /// Meaning of the keys, as far as the unit has the systems and instruments for them, and the way to take off with an aircraft that lifts off at a speed in knots.
    pub fn help(&self, handling: Handling, systems: [bool; SPECIAL_KEYS], instruments: bool, takeoff: Option<f64>) -> String {
        let present: Vec<_> = SYSTEMS.into_iter().zip(systems).filter(|(_, present)| *present).map(|(system, _)| system).collect();
        let keys: Vec<&str> = present.iter().map(|(key, _)| *key).collect();
        let names: Vec<&str> = present.iter().map(|(_, name)| self.pick(*name)).collect();
        let line = if present.is_empty() { String::new() } else { format!("{:<14}{}\n", keys.join(" "), names.join(self.pick(BETWEEN))) };
        let panel = if instruments { format!("{}\n", self.pick(PANEL)) } else { String::new() };
        let all = match handling {
            Handling::Aircraft => AIRCRAFT,
            Handling::Ship => SHIP,
            Handling::Vehicle => VEHICLE,
        };
        let keys = self.pick(all).replace("{systems}\n", &line).replace("{panel}\n", &panel);
        // The pilot only needs the speed to the nearest 5 knots.
        let speed = takeoff.map(|knots| (knots / 5.0).round() * 5.0);
        let way = speed.map(|s| format!("\n\n{}", self.pick(TAKEOFF).replace("{speed}", &format!("{s:.0}"))));
        format!("{keys}{}", way.unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn help_names_the_speed_of_the_aircraft() {
        for language in ["ja", "en"] {
            let words = Words::of(language);
            let help = |takeoff| words.help(Handling::Aircraft, [true; SPECIAL_KEYS], true, takeoff);
            assert!(help(Some(97.8)).lines().last().unwrap().contains("100 kt"));
            assert!(!help(None).contains("kt") && !help(Some(138.0)).contains('{'));
        }
    }

    #[test]
    fn both_languages_explain_the_same_keys() {
        for handling in [Handling::Aircraft, Handling::Ship, Handling::Vehicle] {
            let keys = |language: &str| Words::of(language).help(handling, [true; SPECIAL_KEYS], true, None).lines().map(|l| l.split_whitespace().next().unwrap().trim_end_matches(',').to_string()).collect::<Vec<_>>();
            let same = |(ja, en): (&String, &String)| ja == en || !ja.is_ascii();
            let (ja, en) = (keys("ja"), keys("en"));
            assert!(ja.len() == en.len() && ja.iter().zip(&en).all(same), "{ja:?} {en:?}");
        }
    }

    #[test]
    fn help_lists_only_what_a_unit_has() {
        let line = |systems| Words::of("en").help(Handling::Vehicle, systems, false, None).lines().find(|l| l.contains("decoys") || l.contains("radar")).map(|l| l.to_string());
        assert_eq!(line([true; SPECIAL_KEYS]).unwrap(), "G C J R       set up, pack, decoys, jammer, radar");
        assert_eq!(line([false, true, true, true]).unwrap(), "C J R         decoys, jammer, radar");
        assert_eq!(line([false, false, false, true]).unwrap(), "R             radar");
        assert_eq!(line([false; SPECIAL_KEYS]), None);
        assert!(!Words::of("ja").help(Handling::Vehicle, [false; SPECIAL_KEYS], false, None).contains('{'));
        let panel = |instruments| Words::of("en").help(Handling::Aircraft, [true; SPECIAL_KEYS], instruments, None);
        assert!(panel(true).contains("Z M  ") && !panel(false).contains("Z M  ") && !panel(false).contains('{'));
    }
}
