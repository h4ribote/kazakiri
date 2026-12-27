//! Maps and vehicles for tests on land. They need the module `support` beside them.
#![allow(dead_code)]

use super::support::{add_map, add_unit, library, try_world};
use kazakiri_data::Library;
use kazakiri_sim::World;

/// Land with simple shapes around the middle of the map.
const MAPS: &[(&str, &str)] = &[
    ("test:meadow", "name = 'Meadow'\nsize = '20km'\nlayers.land = { type = 'plateau', at = [0, 0], radius = '4km', height = '50m', blend = '1km' }"),
    // The steepest part of the hill rises by 17 degrees at a distance of 1 km.
    ("test:hill", "name = 'Hill'\nsize = '20km'\nlayers.land = { type = 'plateau', at = [0, 0], radius = '4km', height = '50m', blend = '1km' }\nlayers.hill = { type = 'plateau', at = [0, 0], radius = '500m', height = '250m', blend = '1km' }"),
    ("test:cliff", "name = 'Cliff'\nsize = '20km'\nlayers.land = { type = 'plateau', at = [0, 0], radius = '4km', height = '50m', blend = '1km' }\nlayers.hill = { type = 'plateau', at = [0, 0], radius = '300m', height = '350m', blend = '400m' }"),
    // The shore is reached 640 m from the middle.
    ("test:coast", "name = 'Coast'\nsize = '20km'\nlayers.land = { type = 'plateau', at = [0, 0], radius = '500m', height = '5m', blend = '600m' }"),
    // A ridge from the west to the east without a way over it, 100 m high and open in the east.
    (
        "test:ridge",
        "name = 'Ridge'\nsize = '20km'\nlayers.land = { type = 'plateau', at = [0, 0], radius = '4km', height = '50m', blend = '1km' }\nlayers.a = { type = 'plateau', at = [-600, 0], radius = '40m', height = '150m', blend = '100m' }\nlayers.b = { type = 'plateau', at = [-400, 0], radius = '40m', height = '150m', blend = '100m' }\nlayers.c = { type = 'plateau', at = [-200, 0], radius = '40m', height = '150m', blend = '100m' }\nlayers.d = { type = 'plateau', at = [0, 0], radius = '40m', height = '150m', blend = '100m' }\nlayers.e = { type = 'plateau', at = [200, 0], radius = '40m', height = '150m', blend = '100m' }",
    ),
];

const UNITS: &[(&str, &str)] = &[
    (
        "test:tank",
        r#"
        name = "Tank"
        class = "vehicle"
        health = 100
        signature = { front = "10m2", side = "20m2", rear = "10m2" }
        [motion]
        type = "vehicle"
        length = "7m"
        width = "3.6m"
        height = "2.4m"
        center = [0.0, 1.0, 3.5]
        contacts = [[-1.4, 0.0, 0.8], [1.4, 0.0, 0.8], [-1.4, 0.0, 6.2], [1.4, 0.0, 6.2]]
        max_speed = "18m/s"
        reverse_speed = "6m/s"
        response = "14s"
        steering = { pivot = "40deg/s" }
        climb = "30deg"
        ford = "1.2m"
        wreck_stays = "60s"
        "#,
    ),
    (
        "test:car",
        r#"
        name = "Car"
        class = "vehicle"
        health = 30
        signature = { front = "6m2", side = "12m2", rear = "6m2" }
        [motion]
        type = "vehicle"
        length = "6m"
        width = "2.6m"
        height = "2.4m"
        center = [0.0, 1.0, 3.0]
        contacts = [[-1.1, 0.0, 0.9], [1.1, 0.0, 0.9], [-1.1, 0.0, 5.1], [1.1, 0.0, 5.1]]
        max_speed = "25m/s"
        reverse_speed = "5m/s"
        response = "14s"
        steering = { radius = "8m" }
        climb = "28deg"
        ford = "1.2m"
        "#,
    ),
    // Tank with eyes and an automatic gun.
    (
        "test:hunter",
        r#"
        name = "Hunter"
        class = "vehicle"
        health = 100
        signature = { front = "10m2", side = "20m2", rear = "10m2" }
        [motion]
        type = "vehicle"
        length = "7m"
        width = "3.6m"
        height = "2.4m"
        center = [0.0, 1.0, 3.5]
        contacts = [[-1.4, 0.0, 0.8], [1.4, 0.0, 0.8], [-1.4, 0.0, 6.2], [1.4, 0.0, 6.2]]
        max_speed = "18m/s"
        reverse_speed = "6m/s"
        response = "14s"
        steering = { pivot = "40deg/s" }
        climb = "30deg"
        ford = "1.2m"
        wreck_stays = "60s"
        [components.eyes]
        type = "optic"
        range = "2km"
        detects = ["vehicle"]
        [components.gun]
        type = "gun"
        range = "800m"
        rate = 4
        rounds = 400
        speed = "900m/s"
        damage = 10
        spread = "0.3deg"
        burst = "1s"
        turret = {}
        [components.gunner]
        type = "fire_control"
        weapons = ["gun"]
        engages = ["vehicle"]
        reaction = "2s"
        "#,
    ),
    // Car with eyes and guided missiles on a rail, which only its crew launches.
    (
        "test:lancer",
        r#"
        name = "Lancer"
        class = "vehicle"
        health = 30
        signature = { front = "6m2", side = "12m2", rear = "6m2" }
        [motion]
        type = "vehicle"
        length = "6m"
        width = "2.6m"
        height = "2.4m"
        center = [0.0, 1.0, 3.0]
        contacts = [[-1.1, 0.0, 0.9], [1.1, 0.0, 0.9], [-1.1, 0.0, 5.1], [1.1, 0.0, 5.1]]
        max_speed = "25m/s"
        reverse_speed = "5m/s"
        response = "14s"
        steering = { radius = "8m" }
        climb = "28deg"
        [components.eyes]
        type = "optic"
        range = "2500m"
        detects = ["vehicle"]
        [components.rail]
        type = "launcher"
        unit = "test:lance"
        count = 4
        against = ["vehicle"]
        interval = "5s"
        range = ["100m", "2km"]
        speed = "120m/s"
        direct = true
        turret = { rate = "30deg/s", elevation = ["1deg", "20deg"] }
        "#,
    ),
    (
        "test:lance",
        r#"
        name = "Lance"
        class = "missile"
        signature = { front = "0.01m2", side = "0.01m2", rear = "0.01m2" }
        motion = { type = "missile", stages = [{ acceleration = "20g", time = "20s", speed = "200m/s" }], drag = 0.0001, max_load = 15, corner_speed = "100m/s", stall_speed = "40m/s", lifetime = "20s" }
        [components.head]
        type = "warhead"
        damage = 400
        radius = "5m"
        fuse = "0m"
        arming = "0.2s"
        [logic]
        steer = { block = "guide", input = "launch.track", law = { pro_nav = 4 } }
        "#,
    ),
    (
        "test:strong_tank",
        r#"
        name = "Strong tank"
        class = "vehicle"
        health = 300
        signature = { front = "10m2", side = "20m2", rear = "10m2" }
        [motion]
        type = "vehicle"
        length = "7m"
        width = "3.6m"
        height = "2.4m"
        center = [0.0, 1.0, 3.5]
        contacts = [[-1.4, 0.0, 0.8], [1.4, 0.0, 0.8], [-1.4, 0.0, 6.2], [1.4, 0.0, 6.2]]
        max_speed = "18m/s"
        reverse_speed = "6m/s"
        response = "14s"
        steering = { pivot = "40deg/s" }
        climb = "30deg"
        "#,
    ),
    ("test:house", "name = 'House'\nclass = 'structure'\nhealth = 100\nsize = '12m'\nsignature = { front = '1m2', side = '1m2', rear = '1m2' }\nmotion = { type = 'fixed' }"),
    ("test:hall", "name = 'Hall'\nclass = 'structure'\nhealth = 100\nsize = '60m'\nsignature = { front = '1m2', side = '1m2', rear = '1m2' }\nmotion = { type = 'fixed' }"),
    // Bomb that destroys any vehicle.
    ("test:charge", "name = 'Charge'\nclass = 'missile'\nsignature = { front = '1m2', side = '1m2', rear = '1m2' }\nmotion = { type = 'missile', drag = 0.0, max_load = 0, lifetime = '10s' }\ncomponents.head = { type = 'warhead', damage = 10000, radius = '5m', fuse = '0m', arming = '0s' }"),
];

pub fn land_library() -> Library {
    let mut library = library();
    // Trees do not grow above the tree line, which lies below the land of these maps.
    MAPS.iter().for_each(|(id, text)| add_map(&mut library, id, &format!("{text}\nground = {{ tree_line = '-1km' }}")));
    add_map(&mut library, "test:wood", &format!("{}\nareas.wood = {{ cover = 'std:conifer_wood', at = [0, 0], radius = '500m', density = 0.52 }}", MAPS[0].1));
    UNITS.iter().for_each(|(id, text)| add_unit(&mut library, id, text));
    library
}

/// World on one of the maps above or on another one for tests.
pub fn land_world(map: &str, text: &str) -> World {
    try_world(land_library(), map, text, 1).unwrap_or_else(|e| panic!("{e}"))
}
