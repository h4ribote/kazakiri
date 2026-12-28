//! Meaning of the keys for every kind of controls.

use super::Words;
use crate::hands::Handling;
use crate::settings::Piloting;

/// Controls to explain, with what the explanation depends on.
#[derive(Clone, Copy)]
pub enum Lesson {
    /// With the speed in knots at which it lifts off and comes in, it learns how to take off, or in the air how to land.
    Aircraft { place: Whereabouts, speed: Option<f64> },
    Drone { piloting: Piloting },
    Crew,
    Helicopter { piloting: Piloting, retracts: bool },
    Ship,
    Submarine,
    Vehicle,
    Post,
}

/// Where an aircraft is, which decides what its pilot has to do next.
#[derive(Clone, Copy, PartialEq)]
pub enum Whereabouts {
    Ground,
    /// The crew of a ship holds it on the deck.
    Deck,
    Air,
}

/// The keys of an aircraft in both languages. In every such text, the line `{systems}` stands for the keys of decoys, jammer, radar, masts and sonars, and `{panel}` for those of the instruments.
const AIRCRAFT: [&str; 2] = [
    "\
マウス        操縦桿 (手前で機首上げ)
W S A D       機首下げ 上げ 左右の傾き
Q E           方向舵、地上では前輪
Shift Ctrl    推力 (100 % で押し直すと再燃焼)
G F B         脚、フラップ、ブレーキ
L             近い飛行場に自動で着陸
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
L             land by itself on a near airfield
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

/// The keys for whoever commands the crew of an aircraft and watches the map.
const CREW: [&str; 2] = [
    "\
Tab           地図 (レーダーの画面)
A D           針路を左右に変える
Shift Ctrl    高度を上げる、下げる
W S           速度を上げる、下げる
B             カーソルの場所を回る、直進に戻る
L             近い飛行場に自動で着陸
T             次の探知目標を選ぶ
Y 中ボタン    中央の目標を選ぶ、もう一度で解除
{systems}
マウス        見回す、地図のカーソル
V ホイール    視点、距離、地図の拡大
{panel}
N , .         次のユニットに移る、時間の加速
F3 F12        性能、画像
H Esc         この説明、一時停止",
    "\
Tab           map (screen of the radar)
A D           course to the left, right
Shift Ctrl    go higher, lower
W S           fly faster, slower
B             circle the cursor, go straight on
L             land on a near airfield
T             next contact
Y, middle     contact in the middle, again: none
{systems}
Mouse         look around, cursor of the map
V, wheel      view, distance, scale of the map
{panel}
N , .         next unit, speed of time
F3 F12        frame rate, screenshot
H Esc         this help, pause",
];

/// The keys of a drone whose automatic pilot follows them.
const DRONE: [&str; 2] = [
    "\
A D           針路を左右に変える
Shift Ctrl    高度を上げる、下げる
W S           速度を上げる、下げる
B             見ている場所の周りを回る、直進に戻る
L             近い飛行場に自動で着陸
マウス        カメラを動かす
右ボタン      拡大 (ホイールで倍率)
T             次の探知目標を選ぶ
Y 中ボタン    中央の目標を選ぶ、もう一度で解除
{systems}
V ホイール    カメラの視点、機体との距離
N , .         次のユニットに移る、時間の加速
Tab F3 F12    地図で目標や場所を選ぶ、性能、画像
H Esc         この説明、一時停止",
    "\
A D           change the course to the left, right
Shift Ctrl    go higher, lower
W S           fly faster, slower
B             circle around what you see, go straight on
L             land by itself on a near airfield
Mouse         move the camera
Right button  magnify (wheel: strength)
T             next contact
Y, middle     contact in the middle, again: none
{systems}
V, wheel      view of the camera, distance
N , .         next unit, speed of time
Tab F3 F12    map, frame rate, screenshot
H Esc         this help, pause",
];

/// The same for one that the mouse flies.
const DRONE_STICK: [&str; 2] = [
    "\
マウス        操縦桿 (手前で機首上げ)
W S A D       機首下げ 上げ 左右の傾き
Q E           方向舵、地上では前輪
Shift Ctrl    推力
G F           脚、フラップ
B             見ている場所の周りを回る、直進に戻る
L             近い飛行場に自動で着陸
右ボタン     水平に飛ばし、カメラを動かす
T             次の探知目標を選ぶ
Y 中ボタン    中央の目標を選ぶ、もう一度で解除
{systems}
V ホイール    カメラの視点、機体との距離
N , .         次のユニットに移る、時間の加速
Tab F3 F12    地図で目標や場所を選ぶ、性能、画像
H Esc         この説明、一時停止",
    "\
Mouse         stick (pull: nose up)
W S A D       nose down, up, roll left, right
Q E           rudder, on the ground front wheel
Shift Ctrl    power
G F           gear, flaps
B             circle around what you see, go straight on
L             land by itself on a near airfield
Right button fly level, move the camera
T             next contact
Y, middle     contact in the middle, again: none
{systems}
V, wheel      view of the camera, distance
N , .         next unit, speed of time
Tab F3 F12    map, frame rate, screenshot
H Esc         this help, pause",
];

/// The keys of a helicopter that keys fly, where the line `{gear}` stands for a landing gear that can be retracted.
const HELICOPTER: [&str; 2] = [
    "\
W S           前進、後退 (離すと止まる)
W W           2 度押すと前進し続ける、B で停止
A D           左右に向きを変える
Q E           左右に動く
Shift Ctrl    上昇、降下 (離すと高さを保つ)
L             近くに自動で降りる
{gear}
マウス       見回す。機関砲は画面の中央を狙う
Space 左      発射 (機関砲は押している間続く)
右ボタン      照準器で拡大 (ホイールで倍率)
T             次の探知目標を選ぶ
Y 中ボタン    中央の目標を選ぶ、もう一度で解除
1 2 ... X     兵装を選ぶ
{systems}
V ホイール    コックピット、機体との距離
{panel}
N , .         次のユニットに移る、時間の加速
Tab F3 F12    地図で目標や場所を選ぶ、性能、画像
H Esc         この説明、一時停止",
    "\
W S           fly ahead, back (let go: stop)
W W           pressed twice: keep going, B stops
A D           turn left, right
Q E           move left, right
Shift Ctrl    climb, descend (let go: hold height)
L             land by itself near here
{gear}
Mouse        look; the gun aims at the middle
Space, left   fire (the gun goes on while held)
Right button  magnify (wheel: strength)
T             next contact
Y, middle     contact in the middle, again: none
1 2 ... X     select weapon
{systems}
V, wheel      cockpit, distance to the helicopter
{panel}
N , .         next unit, speed of time
Tab F3 F12    map, frame rate, screenshot
H Esc         this help, pause",
];

/// The same for one that the mouse flies.
const HELICOPTER_STICK: [&str; 2] = [
    "\
マウス        操縦桿 (奥で前進、手前で後退)
W S A D       操縦桿の代わり
Q E           左右に向きを変える
Shift Ctrl    上昇、降下 (離すと高さを保つ)
B             止まって空中に留まる
L             近くに自動で降りる
{gear}
右ボタン      空中で止まり、照準器で狙う
Space 左      発射 (機関砲は押している間続く)
T             次の探知目標を選ぶ
Y 中ボタン    中央の目標を選ぶ、もう一度で解除
1 2 ... X     兵装を選ぶ
{systems}
V ホイール    コックピット、機体との距離
{panel}
N , .         次のユニットに移る、時間の加速
Tab F3 F12    地図で目標や場所を選ぶ、性能、画像
H Esc         この説明、一時停止",
    "\
Mouse         stick (push: ahead, pull: back)
W S A D       the same with keys
Q E           turn left, right
Shift Ctrl    climb, descend (let go: hold height)
B             stop and hover
L             land by itself near here
{gear}
Right button  hover, aim through the sight
Space, left   fire (the gun goes on while held)
T             next contact
Y, middle     contact in the middle, again: none
1 2 ... X     select weapon
{systems}
V, wheel      cockpit, distance to the helicopter
{panel}
N , .         next unit, speed of time
Tab F3 F12    map, frame rate, screenshot
H Esc         this help, pause",
];
const GEAR: [&str; 2] = ["G             脚を出す、しまう", "G             landing gear"];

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

const SUBMARINE: [&str; 2] = [
    "\
W S           機関の段階を上げる、下げる
A D           舵 (離すと中央に戻る)
Q E           一段深く、一段浅く
マウス        見回す
V 右ボタン    水上では艦橋、水中では潜望鏡から見る
T             次の目標か音を選ぶ
Y 中ボタン    中央の目標を選ぶ、もう一度で解除
1 2 ... X     兵装を選ぶ
Space 左      目標、音、地図の場所へ魚雷を発射
{systems}
ホイール      艦との距離、照準器の倍率
N , .         次のユニットに移る、時間の加速
Tab F3 F12    地図で目標や場所を選ぶ、性能、画像
H Esc         この説明、一時停止",
    "\
W S           engine telegraph up, down
A D           rudder (returns to the middle)
Q E           one stage deeper, higher
Mouse         look around
V, right      bridge, or the periscope under water
T             next contact or sound
Y, middle     contact in the middle, again: none
1 2 ... X     select weapon
Space, left   torpedo at it or at a place on the map
{systems}
Wheel         distance to the boat, magnification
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

/// The keys for a crew that stays where it is.
const POST: [&str; 2] = [
    "\
マウス        見回す。兵器は画面の中央を狙う
T             次の探知目標を選ぶ
Y 中ボタン    中央の目標を選ぶ、もう一度で解除
Space 左      発射
右ボタン      照準器で拡大 (ホイールで倍率)
1 2 ... X     兵装を選ぶ
F             近くの輸送車に乗る
{systems}
V ホイール    陣地の中の視点、陣地との距離
N , .         次のユニットに移る、時間の加速
Tab F3 F12    地図で目標や場所を選ぶ、性能、画像
H Esc         この説明、一時停止",
    "\
Mouse         look; weapons aim at the middle
T             next contact
Y, middle     contact in the middle, again: none
Space, left   fire
Right button  magnify (wheel: strength)
1 2 ... X     select weapon
F             get aboard a carrier nearby
{systems}
V, wheel      view from the post, distance
N , .         next unit, speed of time
Tab F3 F12    map, frame rate, screenshot
H Esc         this help, pause",
];

/// Keys of the large map, and the same where the mouse is the stick.
const MAP: [&str; 2] = [
    "左 Enter: 目標か場所を選ぶ   右 BackSpace: 解除\n矢印: カーソル   ホイール PgUp PgDn: 拡大   Home: 自分   Tab: 閉じる",
    "Left, Enter: choose target or place   Right, Backspace: clear\nArrows: cursor   Wheel, PgUp, PgDn: zoom   Home: own unit   Tab: close",
];
const MAP_BESIDE_THE_STICK: [&str; 2] = [
    "右 + マウス 矢印: カーソル   左 Enter: 目標か場所を選ぶ\nBackSpace: 解除   ホイール PgUp PgDn: 拡大   Home: 自分   Tab: 閉じる",
    "Right + mouse, arrows: cursor   Left, Enter: choose target or place\nBackspace: clear   Wheel, PgUp, PgDn: zoom   Home: own unit   Tab: close",
];
/// The same for whoever commands a crew, which circles where the cursor stands.
const MAP_FOR_THE_CREW: [&str; 2] = [
    "左 Enter: 目標を選ぶ   右 BackSpace: 解除   B: カーソルの場所を回る\n矢印: カーソル   ホイール PgUp PgDn: 拡大   Home: 自分   Tab: 閉じる",
    "Left, Enter: choose target   Right, Backspace: clear   B: circle here\nArrows: cursor   Wheel, PgUp, PgDn: zoom   Home: own unit   Tab: close",
];
const PANEL: [&str; 2] = ["Z M           計器盤に寄る、画面のページを替える", "Z M           lean to the panel, turn the page of a screen"];
/// Number of the keys that only some units need.
pub const SPECIAL_KEYS: usize = SYSTEMS.len();
/// Systems that not every unit has, with their keys.
const SYSTEMS: [(&str, [&str; 2]); 9] = [
    ("F K", ["積み降ろし", "load, unload"]),
    ("G", ["展開と撤収", "set up, pack"]),
    ("C", ["チャフ、囮", "decoys"]),
    ("J", ["電波妨害", "jammer"]),
    ("R", ["レーダー", "radar"]),
    ("Z", ["マスト", "masts"]),
    ("G", ["曳航ソナー", "towed sonar"]),
    ("P", ["探信音", "ping"]),
    ("G", ["ランプ", "ramp"]),
];
const BETWEEN: [&str; 2] = ["、", ", "];
/// How to take off, with `{speed}` in place of the speed in knots.
const TAKEOFF: [&str; 2] = ["離陸: F、Shift を押し続ける、{speed} kt で軽く引く", "Takeoff: F, hold Shift, pull gently at {speed} kt"];
/// The same from the deck of a ship, where the crew and the catapult do most of it.
const LAUNCH: [&str; 2] = ["発艦: F、Shift を押し続けて 100 %、甲板を離れたら軽く引く", "Launch: F, hold Shift to 100 %, pull gently after the deck"];
/// The same for a landing. The ball of the lamp stands beside the place to touch down as soon as the gear is down.
const LANDING: [&str; 2] = ["着陸: G、F、{speed} kt、灯の球を横の線に合わせる", "Landing: G, F, {speed} kt, keep the ball at its line"];

impl Words {
    /// Meaning of the keys while the large map is open.
    pub fn map_keys(&self, handling: Handling, piloting: Piloting) -> &'static str {
        self.pick(match handling {
            Handling::Crew => MAP_FOR_THE_CREW,
            _ if handling.has_stick(piloting) => MAP_BESIDE_THE_STICK,
            _ => MAP,
        })
    }

    /// Meaning of the keys, as far as the unit has the systems and instruments for them.
    pub fn help(&self, lesson: Lesson, systems: [bool; SPECIAL_KEYS], instruments: bool) -> String {
        let all = match lesson {
            Lesson::Aircraft { .. } => AIRCRAFT,
            Lesson::Drone { piloting: Piloting::Keys } => DRONE,
            Lesson::Drone { piloting: Piloting::Stick } => DRONE_STICK,
            Lesson::Crew => CREW,
            Lesson::Helicopter { piloting: Piloting::Keys, .. } => HELICOPTER,
            Lesson::Helicopter { piloting: Piloting::Stick, .. } => HELICOPTER_STICK,
            Lesson::Ship => SHIP,
            Lesson::Submarine => SUBMARINE,
            Lesson::Vehicle => VEHICLE,
            Lesson::Post => POST,
        };
        let present: Vec<_> = SYSTEMS.into_iter().zip(systems).filter(|(_, present)| *present).map(|(system, _)| system).collect();
        let keys: Vec<&str> = present.iter().map(|(key, _)| *key).collect();
        let names: Vec<&str> = present.iter().map(|(_, name)| self.pick(*name)).collect();
        let line = if present.is_empty() { String::new() } else { format!("{:<14}{}\n", keys.join(" "), names.join(self.pick(BETWEEN))) };
        let panel = if instruments { format!("{}\n", self.pick(PANEL)) } else { String::new() };
        let keys = self.pick(all).replace("{systems}\n", &line).replace("{panel}\n", &panel);
        match lesson {
            // The pilot only needs the speed to the nearest 5 knots.
            Lesson::Aircraft { place, speed: Some(knots) } => {
                let last = match place {
                    Whereabouts::Ground => TAKEOFF,
                    Whereabouts::Deck => LAUNCH,
                    Whereabouts::Air => LANDING,
                };
                format!("{keys}\n\n{}", self.pick(last).replace("{speed}", &format!("{:.0}", (knots / 5.0).round() * 5.0)))
            }
            Lesson::Helicopter { retracts, .. } => keys.replace("{gear}\n", &if retracts { format!("{}\n", self.pick(GEAR)) } else { String::new() }),
            _ => keys,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn help_names_the_speed_of_the_aircraft() {
        for language in ["ja", "en"] {
            let words = Words::of(language);
            let help = |place, speed| words.help(Lesson::Aircraft { place, speed }, [true; SPECIAL_KEYS], true);
            let last = |place| help(place, Some(97.8)).lines().last().unwrap().to_string();
            assert!([Whereabouts::Ground, Whereabouts::Air].iter().all(|p| last(*p).contains("100 kt") && !help(*p, Some(138.0)).contains('{')));
            assert!(!help(Whereabouts::Ground, None).contains("kt") && last(Whereabouts::Ground) != last(Whereabouts::Air));
            // A catapult gives the speed, so that the pilot has none to wait for.
            assert!(!last(Whereabouts::Deck).contains("kt") && last(Whereabouts::Deck).contains("Shift"));
        }
    }

    #[test]
    fn both_languages_explain_the_same_keys() {
        let helicopter = |piloting| Lesson::Helicopter { piloting, retracts: true };
        for lesson in [Lesson::Aircraft { place: Whereabouts::Air, speed: None }, helicopter(Piloting::Keys), helicopter(Piloting::Stick), Lesson::Drone { piloting: Piloting::Keys }, Lesson::Drone { piloting: Piloting::Stick }, Lesson::Crew, Lesson::Ship, Lesson::Submarine, Lesson::Vehicle, Lesson::Post] {
            let keys = |language: &str| Words::of(language).help(lesson, [true; SPECIAL_KEYS], true).lines().map(|l| l.split_whitespace().next().unwrap().trim_end_matches(',').to_string()).collect::<Vec<_>>();
            let same = |(ja, en): (&String, &String)| ja == en || !ja.is_ascii();
            let (ja, en) = (keys("ja"), keys("en"));
            assert!(ja.len() == en.len() && ja.iter().zip(&en).all(same), "{ja:?} {en:?}");
        }
    }

    #[test]
    fn help_lists_only_what_a_unit_has() {
        let line = |systems| Words::of("en").help(Lesson::Vehicle, systems, false).lines().find(|l| l.contains("decoys") || l.contains("radar")).map(|l| l.to_string());
        assert_eq!(line([true, true, true, true, true, false, false, false, false]).unwrap(), "F K G C J R   load, unload, set up, pack, decoys, jammer, radar");
        assert_eq!(line([false, false, true, true, true, false, false, false, false]).unwrap(), "C J R         decoys, jammer, radar");
        assert_eq!(line([false, false, false, false, true, true, true, true, false]).unwrap(), "R Z G P       radar, masts, towed sonar, ping");
        assert_eq!(line([true, false, true, false, true, false, false, false, true]).unwrap(), "F K C R G     load, unload, decoys, radar, ramp");
        assert_eq!(line([false; SPECIAL_KEYS]), None);
        let bare = |language: &str, lesson| Words::of(language).help(lesson, [false; SPECIAL_KEYS], false);
        assert!([Lesson::Vehicle, Lesson::Post, Lesson::Ship, Lesson::Submarine].into_iter().all(|lesson| !bare("ja", lesson).contains('{')));
        let [ship, boat] = [Lesson::Ship, Lesson::Submarine].map(|lesson| bare("en", lesson));
        assert!(["guns", "defence", "fire"].iter().all(|word| ship.contains(word) && !boat.contains(word)) && boat.contains("torpedo"));
        assert!([&ship, &boat].iter().all(|help| help.contains("1 2 ... X     select weapon")));
        assert!(boat.contains("Q E ") && !ship.contains("Q E "));
        let panel = |instruments| Words::of("en").help(Lesson::Aircraft { place: Whereabouts::Air, speed: None }, [true; SPECIAL_KEYS], instruments);
        assert!(panel(true).contains("Z M  ") && !panel(false).contains("Z M  ") && !panel(false).contains('{'));
        for piloting in [Piloting::Keys, Piloting::Stick] {
            let gear = |retracts| Words::of("en").help(Lesson::Helicopter { piloting, retracts }, [true; SPECIAL_KEYS], true);
            assert!(gear(true).contains("landing gear") && !gear(false).contains("landing gear") && !gear(false).contains('{'));
        }
    }
}
