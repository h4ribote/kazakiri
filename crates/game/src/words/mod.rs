//! Every text of the interface in both languages. Texts of missions and units come from the packs.

mod flood;
mod help;
mod names;
mod sonar;
mod torpedo;

pub use flood::Leaking;
pub use help::{Lesson, SPECIAL_KEYS, Whereabouts};
pub use sonar::Hearing;
pub use torpedo::Running;

use crate::hands::{TELEGRAPH, notch};
use crate::hud::{Danger, Hindrance};
use bevy::prelude::Resource;

#[derive(Resource)]
pub struct Words {
    /// Index of the language in pairs of texts: 0 for Japanese and 1 for English.
    language: usize,

    pub missions: &'static str,
    pub awaited: &'static str,
    pub awaited_note: &'static str,
    pub unplayable: &'static str,
    pub unplayable_note: &'static str,
    pub problems: &'static str,
    pub problem_note: &'static str,
    pub problem_keys: &'static str,
    pub back: &'static str,
    /// Heading of the units that the player can lead in a mission.
    pub units: &'static str,
    pub map: &'static str,
    pub pack: &'static str,
    pub start: &'static str,
    pub quit: &'static str,
    pub menu_keys: &'static str,
    pub loading: &'static str,
    pub loading_keys: &'static str,
    pub paused: &'static str,
    pub last_messages: &'static str,
    pub resume: &'static str,
    pub restart: &'static str,
    pub to_list: &'static str,
    pub success: &'static str,
    pub failure: &'static str,
    /// The mission is not decided, but the player has lost every unit.
    pub no_unit_left: &'static str,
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
    pub hook: &'static str,
    /// Stands before the speed for a landing.
    pub approach: &'static str,
    pub brake: &'static str,
    /// The vehicle swims.
    pub afloat: &'static str,
    pub heading: &'static str,
    pub engine: &'static str,
    pub rudder: &'static str,
    pub defence: &'static str,
    pub depth: &'static str,
    /// Course of time.
    pub time: &'static str,

    pub stall: &'static str,
    pub pull_up: &'static str,
    pub no_fuel: &'static str,
    pub gear_up: &'static str,
    pub missile_warning: &'static str,
    /// Name of the direction of a jammer, and that of the sector of the own one.
    pub noise: &'static str,
    pub covered: &'static str,
    /// Warnings of noise, where `{bearing}` stands for its direction, and of a missile that may home on the radar while that works and while it is silent, where `{time}` stands for the seconds until it arrives.
    disturbed: &'static str,
    hunted: &'static str,
    hidden: &'static str,
    /// Name of a ballistic missile, the warning of one that flies on, and that of one that falls: `{time}` stands for the seconds that are left, and `{where}` for the distance and the bearing of the place.
    pub ballistic: &'static str,
    pub ballistic_seen: &'static str,
    falls: &'static str,
    /// Names of a field of mines and of a way through it, and the warning of a mine ahead, which stands before the distance.
    pub minefield: &'static str,
    pub swept: &'static str,
    pub mine_ahead: &'static str,
    /// Stands before the distance.
    pub shoal: &'static str,
    pub aground: &'static str,
    /// The same for a hovercraft.
    pub stopped: &'static str,
    /// Water below the bow of a landing ship, and land there.
    pub under_the_bow: &'static str,
    pub land: &'static str,
    /// The cargo gets ashore ahead; stands before the distance.
    pub beach_fits: &'static str,
    pub on_the_beach: &'static str,
    pub too_fast_ashore: &'static str,
    /// A submarine works to break free from the ground; `{time}` stands for the seconds that are left.
    pub breaking_free: &'static str,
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
    /// State of a helicopter: power of the engines, height above the ground, engines that run up, positions of the landing gear, and what it does while no key is held.
    pub torque: &'static str,
    pub height: &'static str,
    pub starting: &'static str,
    pub down: &'static str,
    pub up: &'static str,
    pub moving: &'static str,
    pub climb_to_start: &'static str,
    pub cruises: &'static str,
    pub hovers: &'static str,
    /// The descent of a helicopter has ended by itself.
    pub over_water: &'static str,
    /// State of a drone: altitude above the sea, and what its automatic pilot does.
    pub altitude: &'static str,
    pub circles: &'static str,
    /// The same for a crew.
    pub crew_circles: &'static str,
    pub keeps_course: &'static str,
    pub engine_lost: &'static str,
    /// The ground below is too steep to land on.
    pub steep: &'static str,
    pub next_unit: &'static str,
    pub no_seat: &'static str,
    /// Answers to keys that find nothing to do: nothing to choose as a target at all or in the middle of the view, nobody around to load, and an aircraft that stands already.
    pub no_target: &'static str,
    pub none_ahead: &'static str,
    pub no_passenger: &'static str,
    pub already_down: &'static str,
    /// Another unit of the own side is lost, whose name stands before.
    pub fallen: &'static str,

    pub radar: &'static str,
    pub jammer: &'static str,
    /// Periscope and antennas of a submarine.
    pub masts: &'static str,
    pub ramp_name: &'static str,
    pub too_deep: &'static str,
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
    /// The weapon fires at places, and none is chosen.
    no_place: &'static str,
    /// No weapon of the unit fires at places.
    pub no_place_weapon: &'static str,
    /// Circles of the radar on the map: how far it sees fighters and what flies 100 m high, what it cannot see below itself, and sectors in which it sees nothing.
    pub scope_fighter: &'static str,
    pub scope_low: &'static str,
    pub scope_below: &'static str,
    pub scope_blind: &'static str,
    /// State of the radar for whoever commands its crew. `{count}` stands for the number of aircraft, and `{where}` for the distance and the bearing of the nearest one.
    pub scope_silent: &'static str,
    pub scope_clear: &'static str,
    in_the_air: &'static str,
    /// Next shot in a high arc: `{time}` stands for the seconds of its flight, and `{radius}` for the distance within which most shots fall.
    flight: &'static str,
    /// Own shells in high arcs: `{time}` stands for the seconds until the first one comes down, and `{count}` for their number.
    volley: &'static str,
    /// Own units are too near to the place that a high arc goes to.
    pub friends_near: &'static str,
    /// Follows the distance of a contact that only its shots have betrayed.
    pub traced: &'static str,
    /// The same for one whose place comes from listening.
    pub heard: &'static str,
    /// Setting up of a whole vehicle, a component that works only then, and what the crew has to do before it can use the weapon or drive.
    pub setup: &'static str,
    pub folded: &'static str,
    pub set_up_first: &'static str,
    pub pack_first: &'static str,
    /// Values beside the units around or inside of a hold: what the key does with them, and that there are none.
    pub load: &'static str,
    pub unload: &'static str,
    pub get_in: &'static str,
    pub nothing_carried: &'static str,
    /// State of a unit that supplies others, what the crew has to do beside one, and an airfield that serves the side.
    pub serves: &'static str,
    pub waits: &'static str,
    pub halt_to_fill: &'static str,
    pub airfield: &'static str,
    /// The missile arrives only if the target does not turn away, or not at all.
    loose: &'static str,
    beyond: &'static str,
    /// The bomb would strike before its fuse is armed.
    too_low: &'static str,
    /// The mark of a bomb reaches the target after `{time}` seconds, for which a held trigger waits.
    release_in: &'static str,
    pub target: &'static str,
    pub distance: &'static str,
    pub bearing: &'static str,
    pub closure: &'static str,
    pub north: &'static str,

    /// Settings of the engine telegraph.
    orders: [&'static str; TELEGRAPH.len()],
}

impl Words {
    /// Japanese for its language code and English for every other.
    pub fn of(language: &str) -> Words {
        if language == "ja" { JAPANESE } else { ENGLISH }
    }

    /// The one of two texts, in Japanese and in English, that belongs to the language.
    fn pick(&self, texts: [&'static str; 2]) -> &'static str {
        texts[self.language]
    }

    pub fn hindrance(&self, hindrance: Hindrance) -> &'static str {
        match hindrance {
            Hindrance::Unsuitable => self.unsuitable,
            Hindrance::Blocked => self.blocked,
            Hindrance::Loading => self.reloading,
            Hindrance::Outside => self.outside,
            Hindrance::Turning => self.turning,
            Hindrance::NoPlace => self.no_place,
            Hindrance::NoQuarry => self.running(Running::NoQuarry),
            Hindrance::Packed => self.set_up_first,
            Hindrance::Loose => self.loose,
            Hindrance::Beyond => self.beyond,
            Hindrance::TooLow => self.too_low,
            Hindrance::Refused(reason) => self.refusal(reason),
        }
    }

    pub fn danger(&self, danger: Danger) -> &'static str {
        match danger {
            Danger::PullUp => self.pull_up,
            Danger::Stall => self.stall,
            Danger::NoFuel => self.no_fuel,
            Danger::GearUp => self.gear_up,
            Danger::Engine => self.engine_lost,
            Danger::Steep => self.steep,
        }
    }

    /// Direction as an hour of the clock, and whether it lies steeply above or below.
    pub fn clock(&self, hour: u32, above: Option<bool>) -> String {
        let side = above.map_or("", |a| if a { self.above } else { self.under });
        self.clock.replace("{hour}", &hour.to_string()) + side
    }

    /// Time of flight and precision of the next shot in a high arc.
    pub fn flight(&self, seconds: f64, radius: f64) -> String {
        self.flight.replace("{time}", &format!("{seconds:.0}")).replace("{radius}", &distance(radius))
    }

    pub fn jammed(&self, bearing: &str) -> String {
        self.disturbed.replace("{bearing}", bearing)
    }

    /// A missile that may home on the own radar, which works.
    pub fn hunted(&self, seconds: f64) -> String {
        self.hunted.replace("{time}", &format!("{:.0}", seconds.ceil()))
    }

    /// The same while it is silent.
    pub fn hidden(&self, seconds: f64) -> String {
        self.hidden.replace("{time}", &format!("{:.0}", seconds.ceil()))
    }

    /// Fall of a ballistic missile, with the time that is left and the distance and the bearing of the place.
    pub fn comes_down(&self, seconds: f64, distance: &str, bearing: &str) -> String {
        self.falls.replace("{time}", &format!("{:.0}", seconds.ceil())).replace("{where}", &format!("{distance}  {bearing}"))
    }

    /// Time until the mark of a bomb reaches the target.
    pub fn release_in(&self, seconds: f64) -> String {
        self.release_in.replace("{time}", &format!("{:.0}", seconds.ceil()))
    }

    /// Number of aircraft of the enemy, with the distance and the bearing of the nearest one.
    pub fn enemies_in_the_air(&self, count: usize, distance: &str, bearing: &str) -> String {
        self.in_the_air.replace("{count}", &count.to_string()).replace("{where}", &format!("{distance}  {bearing}"))
    }

    /// Own shells in high arcs, with the time until the first one comes down.
    pub fn volley(&self, seconds: f64, count: usize) -> String {
        self.volley.replace("{time}", &format!("{:.0}", seconds.ceil())).replace("{count}", &count.to_string())
    }

    /// Order of the engine telegraph for a share of the highest speed.
    pub fn telegraph(&self, throttle: f64) -> &'static str {
        self.orders[notch(throttle)]
    }
}

const JAPANESE: Words = Words {
    language: 0,

    missions: "ミッション",
    awaited: "確認中",
    awaited_note: "マップを確認している。終わると出撃できる。",
    unplayable: "誤りがあるため開始できない",
    unplayable_note: "このミッションには誤りがあり、開始できない。理由は「問題」に書いてある。",
    problems: "問題",
    problem_note: "パックか設定に誤りがある。関係するもの以外はそのまま遊べる。",
    problem_keys: "上下、ホイール: 動かす   Enter、Esc: 戻る",
    back: "戻る",
    units: "操縦するユニット",
    map: "マップ",
    pack: "パック",
    start: "出撃",
    quit: "終了",
    menu_keys: "上下: 選択   左右: ボタン   Enter: 決定",
    loading: "準備中",
    loading_keys: "Esc: ミッション一覧へ戻る",
    paused: "一時停止",
    last_messages: "最近の無線",
    resume: "続ける",
    restart: "最初からやり直す",
    to_list: "ミッション一覧へ戻る",
    success: "任務成功",
    failure: "任務失敗",
    no_unit_left: "操縦できるユニットがない",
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
    hook: "フック",
    approach: "進入",
    brake: "ブレーキ",
    afloat: "浮航中",
    heading: "針路",
    engine: "機関",
    rudder: "舵",
    defence: "自動防御",
    depth: "深度",
    time: "時間",

    stall: "失速",
    pull_up: "引き起こせ",
    no_fuel: "燃料切れ",
    gear_up: "脚を下ろせ",
    missile_warning: "ミサイル接近",
    noise: "妨害電波",
    covered: "妨害の範囲",
    disturbed: "妨害電波  方位 {bearing}  レーダーの届く距離が縮む",
    hunted: "ミサイルが来る  {time} 秒  R でレーダーを止める",
    hidden: "レーダー停止中  ミサイル {time} 秒",
    ballistic: "弾道ミサイル",
    ballistic_seen: "弾道ミサイルを探知",
    falls: "弾道ミサイル落下  {time} 秒後  {where}",
    minefield: "機雷原",
    swept: "掃海路",
    mine_ahead: "機雷まで",
    shoal: "浅瀬まで",
    aground: "座礁",
    stopped: "進めない",
    under_the_bow: "艦首の水深",
    land: "陸",
    beach_fits: "上陸できる",
    on_the_beach: "浜に乗り上げた",
    too_fast_ashore: "浜に着くには速すぎる",
    breaking_free: "離底中 あと {time} 秒",
    turn_left: "対空ミサイルの死角: 左へ {angle} 度回頭",
    turn_right: "対空ミサイルの死角: 右へ {angle} 度回頭",
    struck: "被弾",
    heavy_damage: "大きな損傷",
    clock: "{hour} 時の方向",
    above: "、上",
    under: "、下",
    held: "自動操縦で水平飛行中   操縦桿を動かすと交代",
    torque: "出力",
    height: "高さ",
    starting: "始動中",
    down: "出ている",
    up: "格納",
    moving: "作動中",
    climb_to_start: "Shift を押し続けると離陸",
    cruises: "前進を維持中   W、S、B で解除",
    hovers: "空中停止中   マウスを動かすと飛ぶ",
    over_water: "海面の手前で降下を止めた",
    altitude: "高度",
    circles: "旋回中   B で直進に戻る",
    crew_circles: "旋回中   A D で針路に戻る",
    keeps_course: "針路を維持中   マウスを動かすと飛ぶ",
    engine_lost: "エンジン停止",
    steep: "着陸できない斜面",
    next_unit: "N: 次のユニットに移る",
    no_seat: "ほかに移れるユニットはない",
    no_target: "選べる目標がない",
    none_ahead: "画面の中央に目標がない",
    no_passenger: "載せられる味方が近くにいない",
    already_down: "もう降りている",
    fallen: "失われた",

    radar: "レーダー",
    jammer: "電波妨害",
    masts: "マスト",
    ramp_name: "ランプ",
    too_deep: "深すぎる",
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
    no_place: "場所か目標を地図で選ぶ (Tab)",
    no_place_weapon: "場所を撃てる兵装がない",
    scope_fighter: "戦闘機が見える範囲",
    scope_low: "高度 100 m が見える範囲",
    scope_below: "真下の死角",
    scope_blind: "死角",
    scope_silent: "レーダー停止中 (R)",
    scope_clear: "敵機なし",
    in_the_air: "敵機 {count}  最も近い {where}",
    flight: "飛翔 {time} 秒  散布 {radius}",
    volley: "弾着まで {time} 秒  飛行中 {count} 発",
    friends_near: "味方が近い",
    traced: " (発射地点)",
    heard: " (音)",
    setup: "展開",
    folded: "格納",
    set_up_first: "展開が必要 (G)",
    pack_first: "動くには先に撤収する (G)",
    load: "載せる",
    unload: "降ろす",
    get_in: "乗り込む",
    nothing_carried: "空",
    serves: "作業中",
    waits: "待機",
    halt_to_fill: "止まると補給を受けられる",
    airfield: "飛行場",
    loose: "遠い: 逃げられると届かない",
    beyond: "ミサイルが届かない",
    too_low: "低すぎて信管が働かない",
    release_in: "目標まで {time} 秒: Space を押し続けると投下",
    target: "攻撃目標",
    distance: "距離",
    bearing: "方位",
    closure: "接近",
    north: "北",

    orders: ["後進全速", "後進半速", "停止", "微速", "半速", "原速", "強速", "最大"],
};

const ENGLISH: Words = Words {
    language: 1,

    missions: "MISSIONS",
    awaited: "being checked",
    awaited_note: "The map is being checked. After that the mission can be started.",
    unplayable: "cannot be started because of mistakes",
    unplayable_note: "This mission has mistakes and cannot be started. The page \"Problems\" tells the reasons.",
    problems: "Problems",
    problem_note: "There are mistakes in the packs or the settings. Everything that they do not concern can be played.",
    problem_keys: "Up/Down, wheel: move   Enter, Esc: back",
    back: "Back",
    units: "Your units",
    map: "Map",
    pack: "Pack",
    start: "Start",
    quit: "Quit",
    menu_keys: "Up/Down: select   Left/Right: button   Enter: confirm",
    loading: "LOADING",
    loading_keys: "Esc: back to the list",
    paused: "PAUSED",
    last_messages: "Last radio messages",
    resume: "Continue",
    restart: "Restart",
    to_list: "Back to the list",
    success: "MISSION ACCOMPLISHED",
    failure: "MISSION FAILED",
    no_unit_left: "NO UNIT LEFT",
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
    hook: "HOOK",
    approach: "APPROACH",
    brake: "BRAKE",
    afloat: "SWIMMING",
    heading: "HDG",
    engine: "ENGINE",
    rudder: "RUDDER",
    defence: "DEFENCE",
    depth: "DEPTH",
    time: "TIME",

    stall: "STALL",
    pull_up: "PULL UP",
    no_fuel: "NO FUEL",
    gear_up: "GEAR",
    missile_warning: "MISSILE",
    noise: "JAMMER",
    covered: "JAMMED SECTOR",
    disturbed: "JAMMED FROM {bearing}  RADAR SEES LESS FAR",
    hunted: "MISSILE COMES  {time} s  R: RADAR OFF",
    hidden: "RADAR SILENT  MISSILE {time} s",
    ballistic: "BALLISTIC MISSILE",
    ballistic_seen: "BALLISTIC MISSILE DETECTED",
    falls: "BALLISTIC MISSILE FALLS  IN {time} s  {where}",
    minefield: "MINEFIELD",
    swept: "SWEPT WAY",
    mine_ahead: "MINE IN",
    shoal: "SHALLOWS IN",
    aground: "AGROUND",
    stopped: "NO WAY AHEAD",
    under_the_bow: "BOW DEPTH",
    land: "LAND",
    beach_fits: "BEACH FITS",
    on_the_beach: "ON THE BEACH",
    too_fast_ashore: "TOO FAST FOR THE BEACH",
    breaking_free: "BREAKING FREE FROM THE BOTTOM  {time} s",
    turn_left: "SAM BLIND SECTOR: TURN LEFT {angle} DEG",
    turn_right: "SAM BLIND SECTOR: TURN RIGHT {angle} DEG",
    struck: "TAKING HITS",
    heavy_damage: "HEAVY DAMAGE",
    clock: "{hour} O'CLOCK",
    above: " HIGH",
    under: " LOW",
    held: "AUTOPILOT HOLDS LEVEL   move the stick to take over",
    torque: "POWER",
    height: "HEIGHT",
    starting: "STARTING",
    down: "DOWN",
    up: "UP",
    moving: "MOVES",
    climb_to_start: "hold Shift to lift off",
    cruises: "KEEPS GOING   W, S or B to end",
    hovers: "HOVERS   move the mouse to fly",
    over_water: "STAYS ABOVE THE WATER",
    altitude: "ALT",
    circles: "CIRCLES   B to go straight on",
    crew_circles: "CIRCLES   A D for a new course",
    keeps_course: "KEEPS COURSE   move the mouse to fly",
    engine_lost: "ENGINES OUT",
    steep: "TOO STEEP TO LAND",
    next_unit: "N: take over the next unit",
    no_seat: "There is no other unit to take over",
    no_target: "There is no target to choose",
    none_ahead: "There is no target in the middle of the view",
    no_passenger: "There is nobody around to load",
    already_down: "The aircraft has landed already",
    fallen: "has been lost",

    radar: "RADAR",
    jammer: "JAMMER",
    masts: "MASTS",
    ramp_name: "RAMP",
    too_deep: "TOO DEEP",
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
    no_place: "CHOOSE A PLACE OR TARGET ON THE MAP (TAB)",
    no_place_weapon: "No weapon of this unit fires at places",
    scope_fighter: "SEES FIGHTERS",
    scope_low: "SEES 100 m HIGH",
    scope_below: "BLIND BELOW",
    scope_blind: "BLIND",
    scope_silent: "RADAR OFF (R)",
    scope_clear: "NO ENEMY AIRCRAFT",
    in_the_air: "ENEMY AIRCRAFT {count}  NEAREST {where}",
    flight: "FLIGHT {time} s  SPREAD {radius}",
    volley: "IMPACT IN {time} s  {count} UNDER WAY",
    friends_near: "FRIENDLY UNITS NEAR",
    traced: " (FIRED HERE)",
    heard: " (HEARD)",
    setup: "SETUP",
    folded: "STOWED",
    set_up_first: "SET UP FIRST (G)",
    pack_first: "PACK UP BEFORE MOVING (G)",
    load: "LOAD",
    unload: "UNLOAD",
    get_in: "GET IN",
    nothing_carried: "EMPTY",
    serves: "AT WORK",
    waits: "WAITING",
    halt_to_fill: "HALT HERE TO BE SUPPLIED",
    airfield: "AIRFIELD",
    loose: "FAR: IT CAN STILL RUN AWAY",
    beyond: "THE MISSILE DOES NOT GET THERE",
    too_low: "TOO LOW FOR THE FUSE",
    release_in: "TARGET IN {time} s: HOLD SPACE TO RELEASE",
    target: "TARGET",
    distance: "RANGE",
    bearing: "BEARING",
    closure: "CLOSURE",
    north: "N",

    orders: ["FULL ASTERN", "HALF ASTERN", "STOP", "SLOW", "HALF", "STANDARD", "FULL", "FLANK"],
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

/// Angle of a bearing to the right of another one in degrees, from -180 to 180.
pub fn aside(bearing: f64, other: f64) -> f64 {
    (bearing - other + 180.0).rem_euclid(360.0) - 180.0
}

/// Minutes and seconds.
pub fn duration(seconds: f64) -> String {
    let whole = seconds.max(0.0) as u64;
    format!("{}:{:02}", whole / 60, whole % 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kazakiri_data::unit::Class;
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
    fn bearings_lie_on_the_shorter_side() {
        assert_eq!([(10.0, 350.0), (350.0, 10.0), (200.0, 190.0), (0.0, 180.0), (725.0, 0.0)].map(|(a, b)| aside(a, b)), [20.0, -20.0, 10.0, -180.0, 5.0]);
    }

    #[test]
    fn durations_have_two_digits_for_seconds() {
        assert_eq!((duration(5.9), duration(754.2)), ("0:05".into(), "12:34".into()));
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
        for class in Class::ALL {
            assert!(Words::of("en").class(class).is_ascii() && !Words::of("ja").class(class).is_ascii());
        }
    }
}
