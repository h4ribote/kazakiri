//! Names of classes, components, states and reasons, each in Japanese and in English.

use super::{Words, distance};
use crate::hands::Handling;
use crate::hud::hits::Hit;
use kazakiri_data::unit::component::{Goods, RadarRole};
use kazakiri_data::unit::{Class, Component};
use kazakiri_sim::Defence;
use kazakiri_sim::deck::Held;
use kazakiri_sim::event::{Refusal, Status};
use kazakiri_sim::ship::{Flaw, Stage};

impl Words {
    pub fn class(&self, class: Class) -> &'static str {
        self.pick(match class {
            Class::Aircraft => ["航空機", "AIRCRAFT"],
            Class::Ship => ["艦船", "SHIP"],
            Class::Submarine => ["潜水艦", "SUBMARINE"],
            Class::Vehicle => ["車両", "VEHICLE"],
            Class::Structure => ["施設", "STRUCTURE"],
            Class::Missile => ["ミサイル", "MISSILE"],
            Class::Torpedo => ["魚雷", "TORPEDO"],
            Class::Mine => ["機雷", "MINE"],
            Class::Shell => ["砲弾", "SHELL"],
            Class::Decoy => ["囮", "DECOY"],
        })
    }

    pub fn radar(&self, role: RadarRole) -> &'static str {
        self.pick(match role {
            RadarRole::Search => ["捜索", "SEARCH"],
            RadarRole::Fire => ["射撃管制", "FIRE CONTROL"],
            RadarRole::Seeker => ["誘導弾", "SEEKER"],
        })
    }

    /// General name of a component.
    pub fn component(&self, component: &Component) -> &'static str {
        self.pick(match component {
            Component::Radar(_) => return self.radar,
            Component::Jammer(_) => return self.jammer,
            Component::Launcher(_) => ["発射装置", "LAUNCHER"],
            Component::Gun(_) => ["機関砲", "GUN"],
            Component::Optic(_) => ["光学照準", "SIGHT"],
            Component::Sonar(_) => ["ソナー", "SONAR"],
            Component::Warning(_) => ["警報装置", "WARNING RECEIVER"],
            Component::Datalink(_) => ["データリンク", "DATALINK"],
            Component::FireControl(_) => ["射撃管制", "FIRE CONTROL"],
            Component::Hold(_) => ["積載", "HOLD"],
            Component::Supply(_) => ["補給", "SUPPLY"],
            Component::Deck(_) => ["飛行甲板", "FLIGHT DECK"],
            Component::Warhead(_) => ["弾頭", "WARHEAD"],
            Component::Wire(_) => ["誘導線", "WIRE"],
        })
    }

    pub fn refusal(&self, reason: Refusal) -> &'static str {
        self.pick(match reason {
            Refusal::Unknown => ["使えない", "NOT AVAILABLE"],
            Refusal::Empty => ["残弾なし", "EMPTY"],
            Refusal::NotReady => ["準備中", "NOT READY"],
            Refusal::Folded => ["展開中", "SETTING UP"],
            Refusal::Broken => ["故障", "BROKEN"],
            Refusal::NoTarget => ["目標未選択", "NO TARGET"],
            Refusal::TooClose => ["近すぎる", "TOO CLOSE"],
            Refusal::TooFar => ["遠すぎる", "TOO FAR"],
            Refusal::UnderWater => ["水中では使えない", "NOT UNDER WATER"],
            Refusal::TooDeep => ["深すぎて撃てない", "TOO DEEP TO LAUNCH"],
            Refusal::Unlit => ["射撃レーダーの捕捉なし", "NO FIRE RADAR ON IT"],
            Refusal::Blocked => ["手前で遮られる", "NO CLEAR SHOT"],
            Refusal::Silent => ["相手のレーダーが止まっている", "ITS RADAR IS SILENT"],
            Refusal::Steep => ["地面の傾きが急すぎる", "THE GROUND IS TOO STEEP"],
            Refusal::Wet => ["水の中では展開できない", "NOT IN WATER"],
            Refusal::NoRoom => ["載せる場所がない", "NO ROOM FOR IT"],
            Refusal::NoExit => ["出口の先に降ろせる場所がない", "NO FREE GROUND AT THE EXIT"],
            Refusal::Moving => ["両方が止まっている必要がある", "BOTH HAVE TO STAND STILL"],
            Refusal::UnderWay => ["先に止まる必要がある", "STOP FIRST"],
            Refusal::TooHigh => ["地面の近くまで降りる必要がある", "COME DOWN TO THE GROUND"],
            Refusal::NoRunway => ["自動で着陸できる滑走路も甲板もない", "NO RUNWAY OR DECK FOR AN AUTOMATIC LANDING"],
            Refusal::NoGround => ["近くに降りられる場所がない", "NO PLACE TO LAND NEAR"],
            Refusal::NoWater => ["水の上ではない", "NOT OVER WATER"],
            Refusal::High => ["高すぎる", "TOO HIGH"],
            Refusal::Fast => ["速すぎる", "TOO FAST"],
        })
    }

    /// Landing by the automatic pilot, which may wait for its turn, with the airfield or the ship and the distance to it, and how the player takes over.
    pub fn lands(&self, goal: Option<(&str, f64)>, waits: bool, has_stick: bool) -> String {
        let what = self.pick(if waits { ["着陸の順番待ち", "WAITS TO LAND"] } else { ["自動で着陸中", "LANDS BY ITSELF"] });
        let how = self.pick(if has_stick { ["操縦桿を動かすと交代", "move the stick to take over"] } else { ["操縦のキーで交代", "a key for flying takes over"] });
        match goal {
            Some((name, way)) => format!("{what}: {name} {}   {how}", distance(way)),
            None => format!("{what}   {how}"),
        }
    }

    /// What the crew of a deck does with the own aircraft, and what it waits for. During a launch there is no time to read.
    pub fn crew(&self, held: Held) -> Option<String> {
        let text = match held {
            Held::Parked => ["甲板に駐機中   Shift で出力を 100 % にすると発艦位置へ運ばれる", "PARKED ON DECK   full power (Shift) brings you to a start"],
            Held::Towed => ["甲板員が機体を移動中", "TOWED BY THE DECK CREW"],
            Held::Ready { reheat: false } => ["発艦位置   F でフラップ、Shift で出力を 100 % にすると射出", "READY TO LAUNCH   flaps (F), then full power (Shift)"],
            Held::Ready { reheat: true } => ["発艦位置   F でフラップ、Shift で出力 100 %、もう一度 Shift で再燃焼", "READY TO LAUNCH   flaps (F), full power (Shift), Shift again for reheat"],
            Held::Waits => ["発艦待ち: ほかの機体が進路にいる", "WAITS UNTIL THE WAY IS CLEAR"],
            Held::Launched => return None,
        };
        Some(self.pick(text).into())
    }

    /// Loading or unloading of a unit that is under way. Its share stands in a bar below, because names often end with a number.
    pub fn passing(&self, loads: bool, name: &str) -> String {
        format!("{}: {name}", self.pick(if loads { ["積み込み中", "LOADING"] } else { ["降ろしている", "UNLOADING"] }))
    }

    /// Stage of the depth of a submarine.
    pub fn stage(&self, stage: Stage) -> &'static str {
        self.pick(match stage {
            Stage::Surface => ["水上", "SURFACE"],
            Stage::Periscope => ["潜望鏡深度", "PERISCOPE"],
            Stage::AboveLayer => ["水温層の上", "ABOVE LAYER"],
            Stage::BelowLayer => ["水温層の下", "BELOW LAYER"],
            Stage::Deep => ["深深度", "DEEP"],
            Stage::Bottom => ["海底", "BOTTOM"],
        })
    }

    /// What a supplier does for the own unit.
    pub fn service(&self, goods: Goods) -> &'static str {
        self.pick(match goods {
            Goods::Ammunition => ["弾薬を補給中", "TAKING AMMUNITION"],
            Goods::Fuel => ["給油中", "REFUELING"],
            Goods::Repair => ["修理中", "UNDER REPAIR"],
        })
    }

    /// The end of it.
    pub fn served(&self, goods: Goods) -> &'static str {
        self.pick(match goods {
            Goods::Ammunition => ["弾薬の補給が終わった", "All weapons are full"],
            Goods::Fuel => ["給油が終わった", "The tanks are full"],
            Goods::Repair => ["修理が終わった", "Everything is repaired"],
        })
    }

    /// Place at which an empty weapon is filled, by its name.
    pub fn filled_at(&self, name: &str) -> String {
        format!("{}: {name}", self.pick(["補給", "SUPPLY"]))
    }

    /// What the own unit can give to others.
    pub fn supplies(&self, gives: &[Goods]) -> String {
        let names = gives.iter().map(|goods| {
            self.pick(match goods {
                Goods::Ammunition => ["弾薬", "AMMUNITION"],
                Goods::Fuel => ["燃料", "FUEL"],
                Goods::Repair => ["修理", "REPAIR"],
            })
        });
        names.collect::<Vec<_>>().join(self.pick(["と", " AND "]))
    }

    /// State of a vehicle that sets up, given the share that is done and whether its crew wants it set up.
    pub fn unfolded(&self, share: f64, wanted: bool) -> String {
        let percent = |share: f64| format!(" {:.0} %", (share * 100.0).floor());
        match (wanted, share) {
            (true, 1.0) => self.pick(["完了", "READY"]).into(),
            (true, _) => self.pick(["展開中", "SETTING UP"]).to_string() + &percent(share),
            (false, 0.0) => self.folded.into(),
            (false, _) => self.pick(["撤収中", "PACKING"]).to_string() + &percent(1.0 - share),
        }
    }

    /// Why the cargo of a ship does not get ashore ahead.
    pub fn flaw(&self, flaw: Flaw) -> &'static str {
        self.pick(match flaw {
            Flaw::Stern => ["船尾が先に着く", "STERN TOUCHES FIRST"],
            Flaw::Deep => ["ランプの先が深い", "TOO DEEP AT THE RAMP"],
            Flaw::Steep => ["急すぎる", "TOO STEEP"],
            Flaw::Blocked => ["行く手に障害物", "SOMETHING IN THE WAY"],
        })
    }

    /// State of a ramp, given how far it is down and whether it shall be.
    pub fn ramp(&self, out: f64, wanted: bool) -> String {
        match (wanted, out) {
            (true, 1.0) => self.pick(["下りた", "DOWN"]).into(),
            (false, 0.0) => self.pick(["上がった", "UP"]).into(),
            (_, out) => format!("{:.0} %", (out * 100.0).floor()),
        }
    }

    /// Effect of the own shots.
    pub fn hit(&self, hit: Hit) -> &'static str {
        self.pick(match hit {
            Hit::Little => ["効果は小さい", "LITTLE EFFECT"],
            Hit::Full => ["命中", "HIT"],
            Hit::Kill => ["撃破", "DESTROYED"],
        })
    }

    pub fn hull(&self, handling: Handling) -> &'static str {
        self.pick(match handling {
            Handling::Aircraft | Handling::Drone | Handling::Crew | Handling::Helicopter => ["機体", "HULL"],
            Handling::Ship => ["船体", "HULL"],
            Handling::Vehicle => ["車体", "HULL"],
            Handling::Post => ["陣地", "POST"],
        })
    }

    pub fn lost(&self, handling: Handling) -> &'static str {
        self.pick(match handling {
            Handling::Aircraft | Handling::Crew => ["機体を失った", "AIRCRAFT LOST"],
            Handling::Drone => ["無人機を失った", "DRONE LOST"],
            Handling::Helicopter => ["機体を失った", "HELICOPTER LOST"],
            Handling::Ship => ["艦を失った", "SHIP LOST"],
            Handling::Vehicle => ["車両を失った", "VEHICLE LOST"],
            Handling::Post => ["陣地を失った", "POST LOST"],
        })
    }

    pub fn defends(&self, defence: Defence) -> &'static str {
        self.pick(match defence {
            Defence::Free => ["自由", "FREE"],
            Defence::Target => ["指示目標のみ", "TARGET ONLY"],
            Defence::Hold => ["停止", "HOLD"],
        })
    }

    pub fn status(&self, status: Status) -> &'static str {
        self.pick(match status {
            Status::Hidden => ["", ""],
            Status::Open => ["未達成", "open"],
            Status::Complete => ["達成", "complete"],
            Status::Failed => ["失敗", "failed"],
        })
    }
}
