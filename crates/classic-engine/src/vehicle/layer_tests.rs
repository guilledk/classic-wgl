//! v2 layered vehicles: spawn, layer placement and frames, clips, turrets,
//! spin and pivot turns.

use classic_core::components::{
    ClipPlay, Emitter, IsoSprite, IsoVehicle, Light, Role, RoleKind, Transform,
};
use classic_core::tilemap::TILE_M;
use classic_core::types::{FrameTable, VehicleDef};
use classic_core::vehicle_def::{ClipDef, LayerKind};

use super::kinematics::wrap_pi;
use super::layers::{chassis_to_tile, clip_frame, contact_offsets, layer_poses};
use crate::Engine;

fn tank_def() -> VehicleDef {
    serde_json::from_value(serde_json::json!({
        "version": 2, "name": "tank", "directions": 16, "pivot_turn": true,
        "turn_rate_deg_per_sec": 90.0,
        "layers": [
            { "name": "hull", "kind": "hull", "texture": "tankHull",
              "pitch": { "levels": 3, "max_deg": 12.0 } },
            { "name": "track_l", "kind": "gear_side", "texture": "tankTrackL", "side": "left",
              "offset": [0.0, 1.0, 0.3], "spin_frames": 4, "radius_m": 0.5 },
            { "name": "track_r", "kind": "gear_side", "texture": "tankTrackR", "side": "right",
              "offset": [0.0, -1.0, 0.3], "spin_frames": 4, "radius_m": 0.5 },
            { "name": "turret", "kind": "turret", "texture": "tankTurret", "directions": 24,
              "offset": [-0.5, 0.0, 1.2], "fire_frames": 3, "yaw_rate_deg_per_sec": 90.0,
              "pitch": { "levels": 4, "min_deg": -5.0, "max_deg": 25.0 } },
            { "name": "crane", "kind": "tool", "texture": "tankCrane", "parent": "turret",
              "offset": [1.0, 0.0, 0.5],
              "clips": { "swing": { "start": 2, "frames": 6, "fps": 10.0 } } },
            { "name": "crate", "kind": "cargo", "texture": "tankCrate", "visible": false,
              "ghost": false }
        ]
    }))
    .unwrap()
}

fn tables(engine: &mut Engine) {
    for t in ["tankHull", "tankTrackL", "tankTrackR", "tankTurret", "tankCrane", "tankCrate"] {
        engine.frame_tables.insert(
            t.into(),
            FrameTable {
                version: 2,
                sheets: vec![],
                frames: Default::default(),
                dir_interp: false,
                axes: None,
                tilt_interp: false,
                companions: vec![],
            },
        );
    }
}

fn spawn_tank(x: f32, y: f32) -> Engine {
    let mut engine = Engine::new_for_test();
    let tm =
        engine.world.spawn((super::tests::flat_tilemap_pub(24, 24), Role::new(RoleKind::Tilemap)));
    engine.names.insert("tilemap".into(), tm);
    engine.vehicles.insert("tank".into(), tank_def());
    tables(&mut engine);
    assert!(engine.spawn_vehicle("tank", "tank", x, y));
    engine
}

fn frame_name(engine: &Engine, entity: &str) -> String {
    engine.world.get::<&IsoSprite>(engine.names[entity]).unwrap().frame_name.clone().unwrap()
}

fn pos(engine: &Engine, entity: &str) -> glam::Vec3 {
    engine.world.get::<&Transform>(engine.names[entity]).unwrap().position
}

#[test]
fn pure_layer_geometry() {
    let def = tank_def();
    let poses = layer_poses(&def, &[0.0, 0.0, 0.0, std::f32::consts::FRAC_PI_2, 0.0, 0.0]);
    // The crane rides the turret: its offset turns with the turret yaw (a
    // quarter turn clockwise on screen = toward chassis -y).
    let crane = poses[4].pos;
    assert!((crane.x - -0.5).abs() < 1e-5 && (crane.y - -1.0).abs() < 1e-5, "{crane:?}");
    assert!((crane.z - 1.7).abs() < 1e-5);
    assert!((poses[4].yaw - std::f32::consts::FRAC_PI_2).abs() < 1e-6);
    // Contacts: the tracks' footprint, a radius ahead / behind.
    let c = contact_offsets(&def);
    assert_eq!(c, [[0.5, 1.0], [0.5, -1.0], [-0.5, 1.0], [-0.5, -1.0]]);
    // Chassis -> tile: forward runs along the heading, left is 90° anticlockwise
    // on screen (heading East: left is North, tile -y).
    let f = chassis_to_tile([TILE_M, 0.0], 0.0);
    let l = chassis_to_tile([0.0, TILE_M], 0.0);
    assert!((f[0] - 1.0).abs() < 1e-6 && f[1].abs() < 1e-6);
    assert!(l[0].abs() < 1e-6 && (l[1] + 1.0).abs() < 1e-6);
    // Clip frames: forward, backward, loop and hold.
    let cd = ClipDef { start: 2, frames: 6, fps: 10.0 };
    let play = |t: f32, speed: f32, repeat: i32| {
        clip_frame(&cd, &ClipPlay { clip: "swing".into(), time: t, speed, repeat })
    };
    assert_eq!(play(0.0, 1.0, 0), (2, false));
    assert_eq!(play(0.35, 1.0, 0), (5, false));
    assert_eq!(play(0.65, 1.0, 0), (2, false), "loops");
    assert_eq!(play(0.65, 1.0, 1), (7, true), "holds the last frame");
    assert_eq!(play(0.0, -1.0, 0), (7, false), "backward starts at the end");
    assert_eq!(play(0.65, -1.0, 1), (2, true), "backward holds the first frame");
    assert_eq!(play(0.2, 2.0, 0), (6, false), "speed scales the fps");
}

#[test]
fn v2_vehicle_spawns_and_places_its_layers() {
    let engine = spawn_tank(8.0, 8.0);
    let tank = engine.names["tank"];
    let v = engine.world.get::<&IsoVehicle>(tank).unwrap();
    assert_eq!(v.directions, 16);
    assert_eq!(v.layers.len(), 6);
    assert_eq!(v.contact_offsets_m.len(), 4);
    assert!((v.wheelbase_m - 1.0).abs() < 1e-5 && (v.track_m - 2.0).abs() < 1e-5);
    assert!(v.pivot_turn);
    drop(v);
    // Layers are entities named `{vehicle}.{layer}`; the hull is the body.
    for l in ["tank.track_l", "tank.track_r", "tank.turret", "tank.crane", "tank.crate"] {
        assert!(engine.names.contains_key(l), "{l}");
    }
    assert!(engine.is_disabled(engine.names["tank.crate"]), "an invisible layer starts hidden");
    assert!(engine.world.get::<&IsoSprite>(engine.names["tank.crate"]).unwrap().no_ghost);
    // Heading 0 (East): the left track sits a metre north (tile -y).
    let body = pos(&engine, "tank");
    let left = pos(&engine, "tank.track_l");
    assert!((left.x - body.x).abs() < 1e-4);
    assert!((left.y - (body.y - 1.0 / TILE_M)).abs() < 1e-4, "{left:?} vs {body:?}");
    // Frames: hull level pitch (index 1 of 3) facing 0 -> 1 * 16 + 0.
    assert_eq!(frame_name(&engine, "tank"), "tankHull_16");
    assert_eq!(frame_name(&engine, "tank.turret"), "tankTurret_0");
    assert_eq!(frame_name(&engine, "tank.crane"), "tankCrane_0");
    // All layers share the vehicle's ghost group.
    let g = |n: &str| engine.world.get::<&IsoSprite>(engine.names[n]).unwrap().ghost_group;
    assert!(g("tank") != 0 && g("tank.turret") == g("tank") && g("tank.crane") == g("tank"));
}

#[test]
fn turret_slews_and_frames_independently() {
    let mut engine = spawn_tank(8.0, 8.0);
    assert!(engine.vehicle_aim_angles("tank", 90.0, 25.0));
    engine.time.delta = 0.5;
    engine.update_vehicles();
    // 90°/s for 0.5 s: 45° = 3 of 24 turret directions; gun pitch at the top.
    let turret = frame_name(&engine, "tank.turret");
    // index = (pitch 3 * fire 3 + fire 0) * 24 + dir 3
    assert_eq!(turret, format!("tankTurret_{}", 9 * 24 + 3));
    engine.update_vehicles();
    assert_eq!(frame_name(&engine, "tank.turret"), format!("tankTurret_{}", 9 * 24 + 6));
    // The crane rides the turret: after 90° it sits on the chassis right.
    let body = pos(&engine, "tank");
    let crane = pos(&engine, "tank.crane");
    let expect = chassis_to_tile([-0.5, -1.0], 0.0);
    assert!((crane.x - body.x - expect[0]).abs() < 1e-3, "{crane:?}");
    assert!((crane.y - body.y - expect[1]).abs() < 1e-3, "{crane:?}");
    // Aiming at a point turns the turret toward it (due south = tile +y).
    assert!(engine.vehicle_aim("tank", 8.0 - 0.5 / TILE_M, 16.0));
    for _ in 0..8 {
        engine.update_vehicles();
    }
    let tank = engine.names["tank"];
    let yaw = engine.world.get::<&IsoVehicle>(tank).unwrap().layers[3].yaw;
    assert!((yaw - std::f32::consts::FRAC_PI_2).abs() < 0.02, "yaw {yaw}");
}

#[test]
fn clips_play_and_layers_toggle() {
    let mut engine = spawn_tank(8.0, 8.0);
    assert!(engine.vehicle_play("tank", "crane", "swing", 1.0, 1));
    assert!(!engine.vehicle_play("tank", "crane", "nope", 1.0, 0));
    assert!(engine.vehicle_play("tank", "turret", super::FIRE_CLIP, 1.0, 1));
    assert!(engine.vehicle_aim_angles("tank", 0.0, 15.0));
    engine.time.delta = 0.25;
    engine.update_vehicles();
    // Crane: 10 fps for 0.25 s = local frame 2 -> clip frame 4, dir 0.
    assert_eq!(frame_name(&engine, "tank.crane"), format!("tankCrane_{}", 4 * 16));
    // Turret fire: 12 fps -> fire frame 2 (of 3); 15° is pitch index 2 of
    // the -5..25 axis; dir 0: (2 * 3 + 2) * 24.
    assert_eq!(frame_name(&engine, "tank.turret"), "tankTurret_192");
    engine.time.delta = 2.0;
    engine.update_vehicles();
    assert_eq!(frame_name(&engine, "tank.crane"), format!("tankCrane_{}", 7 * 16), "holds");
    assert!(engine.vehicle_layer_visible("tank", "crate", true));
    assert!(!engine.is_disabled(engine.names["tank.crate"]));
    assert!(engine.vehicle_layer_color("tank", "hull", [0.5, 0.5, 0.5, 1.0]));
    engine.update_vehicles();
    assert_eq!(
        engine.world.get::<&IsoSprite>(engine.names["tank"]).unwrap().color,
        [0.5, 0.5, 0.5, 1.0]
    );
}

#[test]
fn tracks_spin_with_distance_and_pivot_turns() {
    let mut engine = spawn_tank(8.0, 8.0);
    let tank = engine.names["tank"];
    // Drive a quarter revolution of a 0.5 m track: 2π·0.5/4 metres.
    {
        let mut v = engine.world.get::<&mut IsoVehicle>(tank).unwrap();
        v.odometer_m = std::f32::consts::TAU * 0.5 / 4.0 + 1e-4;
    }
    engine.time.delta = 1e-6;
    engine.update_vehicles();
    assert_eq!(frame_name(&engine, "tank.track_l"), "tankTrackL_16", "spin 1 * 16 dirs");
    assert_eq!(frame_name(&engine, "tank.track_r"), "tankTrackR_16");
    // A pivot turn runs the sides opposite ways.
    {
        let mut v = engine.world.get::<&mut IsoVehicle>(tank).unwrap();
        v.odometer_m = 0.0;
        v.turned = (std::f32::consts::TAU * 0.5 / 4.0 + 1e-4) / 1.0;
    }
    engine.update_vehicles();
    assert_eq!(frame_name(&engine, "tank.track_l"), "tankTrackL_16", "spin 1 * 16 dirs");
    // The right side ran just over a quarter turn backward: spin 2.
    assert_eq!(frame_name(&engine, "tank.track_r"), "tankTrackR_32");
    // A target far behind: the tank turns in place (no translation).
    let start = pos(&engine, "tank");
    {
        let mut v = engine.world.get::<&mut IsoVehicle>(tank).unwrap();
        v.path = vec![[2, 8]];
        v.path_idx = 0;
        v.reverse_speed = 0.0;
    }
    engine.time.delta = 0.1;
    engine.update_vehicles();
    let after = pos(&engine, "tank");
    assert!(
        (after.x - start.x).abs() < 1e-5 && (after.y - start.y).abs() < 1e-5,
        "pivoted in place"
    );
    assert!(engine.world.get::<&IsoVehicle>(tank).unwrap().heading.abs() > 0.1);
}

fn heading(engine: &Engine) -> f32 {
    engine.world.get::<&IsoVehicle>(engine.names["tank"]).unwrap().heading
}

#[test]
fn vehicle_face_pivots_in_place_or_snaps() {
    use std::f32::consts::FRAC_PI_2;
    let mut engine = spawn_tank(8.0, 8.0);
    let tank = engine.names["tank"];
    engine.world.get::<&mut IsoVehicle>(tank).unwrap().heading = 0.0;
    let start = pos(&engine, "tank");
    // Tracked (`pivot_turn`, 90 deg/s): South (90 tile degrees) in 10 steps
    // of 0.1 s, standing still.
    assert_eq!(engine.vehicle_face("tank", 90.0), 1);
    engine.time.delta = 0.1;
    engine.update_vehicles();
    assert!((heading(&engine) - FRAC_PI_2 / 10.0).abs() < 1e-5, "{}", heading(&engine));
    for _ in 0..9 {
        engine.update_vehicles();
    }
    assert!((heading(&engine) - FRAC_PI_2).abs() < 1e-5, "{}", heading(&engine));
    assert!(engine.world.get::<&IsoVehicle>(tank).unwrap().face.is_none(), "arrived");
    let after = pos(&engine, "tank");
    assert!((after.x - start.x).abs() < 1e-5 && (after.y - start.y).abs() < 1e-5);
    // The short way round: from South to North-East (-45) turns back.
    assert_eq!(engine.vehicle_face("tank", -45.0), 1);
    engine.update_vehicles();
    assert!((heading(&engine) - (FRAC_PI_2 - FRAC_PI_2 / 10.0)).abs() < 1e-5);
    // Wheeled (no pivot turn): it cannot turn standing still, so it snaps.
    engine.world.get::<&mut IsoVehicle>(tank).unwrap().pivot_turn = false;
    assert_eq!(engine.vehicle_face("tank", 180.0), 1);
    engine.update_vehicles();
    assert!((heading(&engine).abs() - std::f32::consts::PI).abs() < 1e-5);
    // Any other command drops a pending face; bad input is refused.
    engine.world.get::<&mut IsoVehicle>(tank).unwrap().pivot_turn = true;
    assert_eq!(engine.vehicle_face("tank", 0.0), 1);
    assert!(engine.vehicle_stop("tank"));
    assert!(engine.world.get::<&IsoVehicle>(tank).unwrap().face.is_none());
    assert_eq!(engine.vehicle_face("tank", f32::NAN), -1);
    assert_eq!(engine.vehicle_face("ghost", 0.0), 0);
}

#[test]
fn an_inverted_layer_tilt_axis_never_panics() {
    // `{"levels": 3, "max_deg": -10}` on the hull (its sheet warps tilt) and
    // on the turret: `apply_layers` clamps to each range every frame.
    let mut def = tank_def();
    let inverted = classic_core::vehicle_def::AngleAxis::symmetric(3, -10.0);
    for l in def.layers.iter_mut().filter(|l| matches!(l.kind, LayerKind::Hull | LayerKind::Turret))
    {
        l.pitch = Some(inverted);
    }
    assert!(def.validate().is_err(), "reported, and registered all the same");
    let mut engine = Engine::new_for_test();
    let tm =
        engine.world.spawn((super::tests::flat_tilemap_pub(24, 24), Role::new(RoleKind::Tilemap)));
    engine.names.insert("tilemap".into(), tm);
    engine.vehicles.insert("tank".into(), def);
    tables(&mut engine);
    let hull = engine.frame_tables.get_mut("tankHull").unwrap();
    (hull.dir_interp, hull.tilt_interp) = (true, true);
    assert!(engine.spawn_vehicle("tank", "tank", 8.0, 8.0));
    let tank = engine.names["tank"];
    engine.world.get::<&mut IsoVehicle>(tank).unwrap().pitch = 0.4;
    assert!(engine.vehicle_aim("tank", 14.0, 9.0));
    engine.time.delta = 0.1;
    engine.update_vehicles();
    assert!(engine.vehicle_aim_angles("tank", 30.0, 45.0));
    engine.update_vehicles();
    let v = engine.world.get::<&IsoVehicle>(tank).unwrap();
    let turret = v.layers.iter().find(|s| s.name == "turret").unwrap();
    assert!((turret.pitch - 10f32.to_radians()).abs() < 1e-6, "held to the range, in order");
}

#[test]
fn vehicle_reverse_to_backs_straight_keeping_heading() {
    // The mule backing over a box: lined up East, the box 3 tiles behind.
    let mut engine = spawn_tank(8.0, 8.0);
    let tank = engine.names["tank"];
    {
        let mut v = engine.world.get::<&mut IsoVehicle>(tank).unwrap();
        v.heading = 0.0;
        v.reverse_speed = 1.0;
    }
    let start = pos(&engine, "tank");
    // Ahead is refused; behind is accepted (its 0.3 sideways offset is not
    // steered for: the heading is kept).
    assert_eq!(engine.vehicle_reverse_to("tank", start.x + 3.0, start.y), -1);
    assert_eq!(engine.vehicle_reverse_to("tank", start.x - 3.0, start.y + 0.3), 1);
    engine.time.delta = 0.1;
    engine.update_vehicles();
    let v = engine.world.get::<&IsoVehicle>(tank).unwrap().reversing;
    assert!(v, "reversing");
    assert!((pos(&engine, "tank").x - (start.x - 0.1)).abs() < 1e-4, "reverse_speed 1 tile/s");
    let mut steps = 1;
    while engine.world.get::<&IsoVehicle>(tank).unwrap().reverse_to.is_some() {
        engine.update_vehicles();
        steps += 1;
        assert!(steps < 100, "never arrived");
    }
    assert_eq!(steps, 30, "3 tiles at 1 tile/s, no overshoot");
    let end = pos(&engine, "tank");
    assert!((end.x - (start.x - 3.0)).abs() < 1e-4, "{end:?}");
    assert!((end.y - start.y).abs() < 1e-5, "straight: no sideways drift");
    assert_eq!(heading(&engine), 0.0, "heading kept");
    // Stopped: the next step does not move it.
    engine.update_vehicles();
    assert!((pos(&engine, "tank").x - end.x).abs() < 1e-6);
    assert!(!engine.world.get::<&IsoVehicle>(tank).unwrap().reversing);
    assert_eq!(engine.vehicle_reverse_to("ghost", 0.0, 0.0), 0);
}

fn socket_tank() -> Engine {
    let mut engine = Engine::new_for_test();
    let tm = engine.world.spawn((
        super::tests::flat_tilemap_pub(24, 24),
        Role::new(RoleKind::Tilemap),
        Transform::new(glam::Vec3::ZERO, glam::Vec3::ONE),
    ));
    engine.names.insert("tilemap".into(), tm);
    let mut def = tank_def();
    def.layers[3].pitch_pivot = Some([0.5, 0.0, 0.6]);
    def.sockets.insert(
        "muzzle".into(),
        classic_core::vehicle_def::SocketDef { layer: "turret".into(), offset: [2.5, 0.0, 0.6] },
    );
    def.sockets.insert(
        "lamp".into(),
        classic_core::vehicle_def::SocketDef { layer: "hull".into(), offset: [1.0, 0.5, 0.8] },
    );
    engine.vehicles.insert("tank".into(), def);
    tables(&mut engine);
    assert!(engine.spawn_vehicle("tank", "tank", 8.0, 8.0));
    engine
}

#[test]
fn sockets_follow_heading_turret_yaw_and_gun_pitch() {
    let mut engine = socket_tank();
    let base = {
        let tank = engine.names["tank"];
        let tf = engine.world.get::<&Transform>(tank).unwrap().position;
        let alt = engine.world.get::<&IsoVehicle>(tank).unwrap().altitude;
        engine.iso_to_world(tf.x, tf.y, alt - engine.height_at(tf.x, tf.y)).unwrap()
    };
    // Heading 0 (East = world +X): a hull socket 1 m forward, 0.5 m left
    // (world +Y), 0.8 m up.
    let lamp = engine.vehicle_socket_pos("tank", "lamp").unwrap();
    assert!((lamp - base - glam::Vec3::new(1.0, 0.5, 0.8)).length() < 1e-4, "{lamp:?}");
    // Turret at (-0.5, 0, 1.2); muzzle 2.5 m forward of the turret origin.
    let muzzle = engine.vehicle_socket_pos("tank", "muzzle").unwrap();
    assert!((muzzle - base - glam::Vec3::new(2.0, 0.0, 1.8)).length() < 1e-4, "{muzzle:?}");
    // Gun pitch 25° about the trunnion (0.5 m forward, 0.6 m up): the muzzle
    // swings on a 2 m arm.
    assert!(engine.vehicle_aim_angles("tank", 0.0, 25.0));
    engine.time.delta = 1e-6;
    engine.update_vehicles();
    let p = 25f32.to_radians();
    let expect = glam::Vec3::new(-0.5 + 0.5 + 2.0 * p.cos(), 0.0, 1.2 + 0.6 + 2.0 * p.sin());
    let muzzle = engine.vehicle_socket_pos("tank", "muzzle").unwrap();
    assert!((muzzle - base - expect).length() < 1e-3, "{muzzle:?} vs {expect:?}");
    // Turret yaw 90° (clockwise on screen: toward the chassis right, world
    // -Y at heading 0): the arm now points right.
    assert!(engine.vehicle_aim_angles("tank", 90.0, 0.0));
    engine.time.delta = 1.0;
    engine.update_vehicles();
    let muzzle = engine.vehicle_socket_pos("tank", "muzzle").unwrap();
    assert!((muzzle - base - glam::Vec3::new(-0.5, -2.5, 1.8)).length() < 1e-3, "{muzzle:?}");
    // The socket frame's forward axis points along the gun.
    let (_, basis) = engine.vehicle_socket_frame("tank", "muzzle").unwrap();
    assert!((basis.x_axis - glam::Vec3::new(0.0, -1.0, 0.0)).length() < 1e-3);
    assert!(engine.vehicle_socket_pos("tank", "nope").is_none());
}

#[test]
fn lights_ride_vehicle_sockets() {
    let mut engine = socket_tank();
    let light: classic_core::components::Light = serde_json::from_value(serde_json::json!({
        "kind": "point", "position": [0.0, 0.0, 0.1], "color": [1, 1, 1], "intensity": 1,
        "radius": 3, "parent": "tank", "socket": "lamp"
    }))
    .unwrap();
    assert_eq!(light.node.as_deref(), Some("lamp"), "`socket` is the node key");
    engine.world.spawn((light,));
    let lamp = engine.vehicle_socket_pos("tank", "lamp").unwrap();
    let lights = engine.gather_lights();
    assert_eq!(lights.len(), 1);
    assert!((lights[0].position - lamp - glam::Vec3::new(0.0, 0.0, 0.1)).length() < 1e-4);
}

/// A 16-direction vehicle teleports at a direction past the first 8 (the
/// mule's scripted reverse teleports every frame): every per-direction table
/// is sized to the direction count, and the teleport reads them by its own
/// length.
#[test]
fn sixteen_direction_vehicles_teleport_past_direction_eight() {
    let mut engine = spawn_tank(8.0, 8.0);
    let tank = engine.names["tank"];
    {
        let v = engine.world.get::<&IsoVehicle>(tank).unwrap();
        assert_eq!(v.body_anchors.len(), 16);
        assert!(v.wheel_anchors.iter().all(|a| a.len() == 16));
        assert!(v.wheel_tile_offsets.iter().all(|a| a.len() == 16));
    }
    for dir in [8u32, 10, 15] {
        engine.world.get::<&mut IsoVehicle>(tank).unwrap().direction = dir;
        assert!(engine.vehicle_teleport("tank", 9.0, 9.0), "teleport at direction {dir}");
        let v = engine.world.get::<&IsoVehicle>(tank).unwrap();
        let step = std::f32::consts::TAU / 16.0;
        assert!((v.heading - dir as f32 * step).abs() < 1e-5);
        drop(v);
        assert_eq!(frame_name(&engine, "tank"), format!("tankHull_{}", 16 + dir));
    }
}

/// Tables of another length (an anchors artifact shorter than the count)
/// wrap instead of panicking.
#[test]
fn dir_entry_wraps_on_the_table_length() {
    use super::kinematics::dir_entry;
    let t = [[0.1, 0.2], [0.3, 0.4]];
    assert_eq!(dir_entry(&t, 0), [0.1, 0.2]);
    assert_eq!(dir_entry(&t, 3), [0.3, 0.4]);
    assert_eq!(dir_entry(&[], 5), [0.0, 0.0]);
}

/// A spot light on a vehicle socket turns its beam with the socket frame:
/// the authored direction is in the socket layer's local frame.
#[test]
fn socket_spot_lights_turn_with_the_vehicle() {
    let mut engine = socket_tank();
    let light: classic_core::components::Light = serde_json::from_value(serde_json::json!({
        "kind": "spot", "position": [0.0, 0.0, 0.0], "color": [1, 1, 1], "intensity": 1,
        "radius": 6, "dir": [1.0, 0.0, -0.25], "cone_angle": 0.4,
        "parent": "tank", "socket": "lamp"
    }))
    .unwrap();
    engine.world.spawn((light,));
    let beam = |engine: &Engine| engine.gather_lights()[0].dir.normalize();
    // Heading 0 (East): forward is world +X.
    let d = beam(&engine);
    assert!((d - glam::Vec3::new(1.0, 0.0, -0.25).normalize()).length() < 1e-4, "{d:?}");
    // A quarter turn clockwise on screen (tile +y, world -Y).
    let tank = engine.names["tank"];
    engine.world.get::<&mut IsoVehicle>(tank).unwrap().heading = std::f32::consts::FRAC_PI_2;
    let d = beam(&engine);
    assert!((d - glam::Vec3::new(0.0, -1.0, -0.25).normalize()).length() < 1e-4, "{d:?}");
}

/// The tank with a rolling hull (pitch and roll 3 × ±12°) and a crate cargo
/// layer baked like the tilted container (pitch 5 × roll 3, ±20°), on a
/// heightfield rising `rise` m per tile toward East.
fn spawn_tilting_tank_on_slope(rise: f32) -> Engine {
    let mut engine = Engine::new_for_test();
    let mut tm = super::tests::flat_tilemap_pub(24, 24);
    tm.height_data = (0..25 * 25).map(|i| (i % 25) as f32 * rise).collect();
    let tm = engine.world.spawn((tm, Role::new(RoleKind::Tilemap)));
    engine.names.insert("tilemap".into(), tm);
    let mut def = tank_def();
    let hull = def.layers.iter_mut().find(|l| l.name == "hull").unwrap();
    hull.roll = Some(classic_core::vehicle_def::AngleAxis::symmetric(3, 12.0));
    let crate_layer = def.layers.iter_mut().find(|l| l.name == "crate").unwrap();
    crate_layer.pitch = Some(classic_core::vehicle_def::AngleAxis::symmetric(5, 20.0));
    crate_layer.roll = Some(classic_core::vehicle_def::AngleAxis::symmetric(3, 20.0));
    classic_core::vehicle_def::validate(&def).expect("cargo may carry pitch / roll");
    engine.vehicles.insert("tank".into(), def);
    tables(&mut engine);
    assert!(engine.spawn_vehicle("tank", "tank", 12.0, 12.0));
    engine
}

fn face(engine: &mut Engine, dir: u32) {
    engine.world.get::<&mut IsoVehicle>(engine.names["tank"]).unwrap().direction = dir;
    assert!(engine.vehicle_teleport("tank", 12.0, 12.0));
}

#[test]
fn cargo_tilt_follows_the_carriers_drawn_frame() {
    // ~8° slope: the hull draws its 12° level, the crate its nearest (10°,
    // then 20° on its roll axis, which has no 10° level).
    let mut engine = spawn_tilting_tank_on_slope(0.1);
    let slope = (0.1 / TILE_M).atan();
    assert!((slope.to_degrees() - 8.1).abs() < 0.1);
    // Facing East (uphill): hull pitch level 2 (+12°), roll level 1.
    face(&mut engine, 0);
    let v = IsoVehicle::clone(&engine.world.get::<&IsoVehicle>(engine.names["tank"]).unwrap());
    assert!((v.pitch - slope).abs() < 1e-3 && v.roll.abs() < 1e-3);
    assert_eq!(frame_name(&engine, "tank"), format!("tankHull_{}", (2 * 3 + 1) * 16));
    // Crate: hull 12° -> its pitch level 3 (10°) of 5, roll level 1.
    assert_eq!(frame_name(&engine, "tank.crate"), format!("tankCrate_{}", (3 * 3 + 1) * 16));
    // Facing South (dir 4): East is left, so the hull rolls left-up.
    face(&mut engine, 4);
    let v = IsoVehicle::clone(&engine.world.get::<&IsoVehicle>(engine.names["tank"]).unwrap());
    assert!(v.pitch.abs() < 1e-3 && (v.roll - slope).abs() < 1e-3, "{} {}", v.pitch, v.roll);
    assert_eq!(v.roll_levels, 3, "a v2 hull's roll axis reaches the chassis");
    assert_eq!(frame_name(&engine, "tank"), format!("tankHull_{}", (3 + 2) * 16 + 4));
    // Crate: hull roll 12° -> its roll level 2 (20°), pitch level 2 (0°).
    assert_eq!(frame_name(&engine, "tank.crate"), format!("tankCrate_{}", (2 * 3 + 2) * 16 + 4));
    // Facing West (downhill, dir 8): nose down.
    face(&mut engine, 8);
    assert_eq!(frame_name(&engine, "tank"), format!("tankHull_{}", 16 + 8));
    assert_eq!(frame_name(&engine, "tank.crate"), format!("tankCrate_{}", (3 + 1) * 16 + 8));
    // Flat ground: every level frame.
    let mut flat = spawn_tilting_tank_on_slope(0.0);
    face(&mut flat, 2);
    assert_eq!(frame_name(&flat, "tank"), format!("tankHull_{}", (3 + 1) * 16 + 2));
    assert_eq!(frame_name(&flat, "tank.crate"), format!("tankCrate_{}", (2 * 3 + 1) * 16 + 2));
}

#[test]
fn a_rolling_hull_takes_its_dead_zone_from_its_finest_axis() {
    // Pitch 3 × ±12° (half-step 6°) and roll 5 × ±12° (half-step 3°).
    let mut engine = Engine::new_for_test();
    let tm =
        engine.world.spawn((super::tests::flat_tilemap_pub(24, 24), Role::new(RoleKind::Tilemap)));
    engine.names.insert("tilemap".into(), tm);
    let mut def = tank_def();
    def.layers[0].roll = Some(classic_core::vehicle_def::AngleAxis::symmetric(5, 12.0));
    engine.vehicles.insert("tank".into(), def);
    tables(&mut engine);
    assert!(engine.spawn_vehicle("tank", "tank", 12.0, 12.0));
    let v = engine.world.get::<&IsoVehicle>(engine.names["tank"]).unwrap();
    assert_eq!((v.pitch_levels, v.roll_levels), (3, 5));
    assert!((v.tilt_dead_zone - 3f32.to_radians()).abs() < 1e-6);
    // Roll only: its own half-step (a pitch-less hull used to get 0).
    let mut engine = Engine::new_for_test();
    let tm =
        engine.world.spawn((super::tests::flat_tilemap_pub(24, 24), Role::new(RoleKind::Tilemap)));
    engine.names.insert("tilemap".into(), tm);
    let mut def = tank_def();
    def.layers[0].pitch = None;
    def.layers[0].roll = Some(classic_core::vehicle_def::AngleAxis::symmetric(3, 12.0));
    engine.vehicles.insert("tank".into(), def);
    tables(&mut engine);
    assert!(engine.spawn_vehicle("tank", "tank", 12.0, 12.0));
    let v = engine.world.get::<&IsoVehicle>(engine.names["tank"]).unwrap();
    assert!((v.tilt_dead_zone - 6f32.to_radians()).abs() < 1e-6);
}

#[test]
fn tilt_interp_draws_the_exact_chassis_tilt_on_hull_and_cargo() {
    // ~8.1° slope: the hull's 3 × ±12° levels snap to 12°, the warp draws 8.1°.
    let mut engine = spawn_tilting_tank_on_slope(0.1);
    for t in ["tankHull", "tankCrate"] {
        let table = engine.frame_tables.get_mut(t).unwrap();
        table.dir_interp = true;
        table.tilt_interp = true;
    }
    face(&mut engine, 0);
    let slope = (0.1 / TILE_M).atan();
    let blend = |e: &Engine, n: &str| {
        e.world.get::<&IsoSprite>(e.names[n]).unwrap().dir_blend.expect("dir_interp blends")
    };
    // Hull: level frame pitch 2 (+12°), warped down to the slope.
    assert_eq!(frame_name(&engine, "tank"), format!("tankHull_{}", (2 * 3 + 1) * 16));
    let want = classic_core::vehicle_def::tilt_residual(0.0, slope, 0.0, 12f32.to_radians(), 0.0);
    let got = blend(&engine, "tank").tilt;
    assert!(got.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-5), "{got:?} vs {want:?}");
    // The crate rides the exact (warped) hull tilt: level 3 (10°), warped to
    // 8.1°, not the hull's 12° level.
    assert_eq!(frame_name(&engine, "tank.crate"), format!("tankCrate_{}", (3 * 3 + 1) * 16));
    let want = classic_core::vehicle_def::tilt_residual(0.0, slope, 0.0, 10f32.to_radians(), 0.0);
    let got = blend(&engine, "tank.crate").tilt;
    assert!(got.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-5), "{got:?} vs {want:?}");
}

#[test]
fn layer_origins_ride_the_full_body_tilt_like_sockets() {
    // On the ~8° slope facing uphill, a layer 1.2 m up (the turret) sits back
    // by ~z·sin(p) along the heading; its sprite anchor and a zero-offset
    // socket on it are the same world point.
    let mut engine = spawn_tilting_tank_on_slope(0.1);
    let tm = engine.names["tilemap"];
    engine.world.insert_one(tm, Transform::new(glam::Vec3::ZERO, glam::Vec3::ONE)).unwrap();
    for (layer, socket) in [("turret", "t0"), ("crate", "c0"), ("track_l", "l0")] {
        let tank = engine.vehicles.get_mut("tank").unwrap();
        tank.sockets.insert(
            socket.into(),
            classic_core::vehicle_def::SocketDef { layer: layer.into(), offset: [0.0; 3] },
        );
    }
    for dir in [0, 4, 6] {
        face(&mut engine, dir);
        for (entity, socket) in
            [("tank.turret", "t0"), ("tank.crate", "c0"), ("tank.track_l", "l0")]
        {
            let e = engine.names[entity];
            let p = engine.world.get::<&Transform>(e).unwrap().position;
            let alt = engine.world.get::<&IsoSprite>(e).unwrap().frame_offset.z;
            let anchor = engine.iso_to_world(p.x, p.y, alt).unwrap();
            let sock = engine.vehicle_socket_pos("tank", socket).unwrap();
            assert!((anchor - sock).length() < 1e-3, "dir {dir} {entity}: {anchor} vs {sock}");
        }
    }
}

/// A mule-like rover: a dir- and tilt-interpolated hull, four wheels (the
/// front pair steering), and a tool off the hull's corner.
pub(super) fn rover_def() -> VehicleDef {
    serde_json::from_value(serde_json::json!({
        "version": 2, "name": "rover", "directions": 16, "turn_rate_deg_per_sec": 75.0,
        "steer_rate_deg_per_sec": 150.0, "reverse_speed": 0.9,
        "layers": [
            { "name": "hull", "kind": "hull", "texture": "roverHull",
              "pitch": { "levels": 3, "max_deg": 20.0 }, "roll": { "levels": 3, "max_deg": 20.0 } },
            { "name": "tool", "kind": "tool", "texture": "roverTool", "offset": [1.29, -1.2, 0.0] },
            { "name": "wheel_fl", "kind": "wheel", "texture": "roverWheel", "offset": [1.19, 1.82, 0.45],
              "spin_frames": 4, "radius_m": 0.09, "steer": { "levels": 3, "max_deg": 25.0 } },
            { "name": "wheel_fr", "kind": "wheel", "texture": "roverWheel", "offset": [1.19, -1.82, 0.45],
              "spin_frames": 4, "radius_m": 0.09, "steer": { "levels": 3, "max_deg": 25.0 } },
            { "name": "wheel_rl", "kind": "wheel", "texture": "roverWheel", "offset": [-1.38, 1.82, 0.45],
              "spin_frames": 4, "radius_m": 0.09 },
            { "name": "wheel_rr", "kind": "wheel", "texture": "roverWheel", "offset": [-1.38, -1.82, 0.45],
              "spin_frames": 4, "radius_m": 0.09 }
        ]
    }))
    .unwrap()
}

fn spawn_rover() -> Engine {
    let mut engine = Engine::new_for_test();
    let tm =
        engine.world.spawn((super::tests::flat_tilemap_pub(24, 24), Role::new(RoleKind::Tilemap)));
    engine.names.insert("tilemap".into(), tm);
    engine.vehicles.insert("rover".into(), rover_def());
    for (t, tilt) in [("roverHull", true), ("roverTool", false), ("roverWheel", false)] {
        engine.frame_tables.insert(
            t.into(),
            FrameTable {
                version: 2,
                sheets: vec![],
                frames: Default::default(),
                dir_interp: true,
                axes: None,
                tilt_interp: tilt,
                companions: vec![],
            },
        );
    }
    assert!(engine.spawn_vehicle("rover", "rover", 12.0, 12.0));
    engine
}

const ROVER_LAYERS: [(&str, [f32; 2]); 6] = [
    ("rover", [0.0, 0.0]),
    ("rover.tool", [1.29, -1.2]),
    ("rover.wheel_fl", [1.19, 1.82]),
    ("rover.wheel_fr", [1.19, -1.82]),
    ("rover.wheel_rl", [-1.38, 1.82]),
    ("rover.wheel_rr", [-1.38, -1.82]),
];

/// Every layer's drawn state: position, frame offset, frame name, scale
/// and direction blend.
fn layer_states(engine: &Engine) -> Vec<String> {
    ROVER_LAYERS
        .iter()
        .map(|(name, _)| {
            let e = engine.names[*name];
            let p = engine.world.get::<&Transform>(e).unwrap().position;
            let s = engine.world.get::<&IsoSprite>(e).unwrap();
            format!(
                "{name} {p:?} {:?} {:?} {:?} {:?} {:?}",
                s.frame_offset, s.frame_name, s.frame, s.scale, s.dir_blend
            )
        })
        .collect()
}

#[test]
fn a_selected_vehicle_poses_exactly_as_an_unselected_one() {
    // Continuous headings (7.3° apart, never on a baked direction):
    // selected or not, the hull warps to the exact heading and tilt
    // and every layer origin and frame follows it (#178: a selected mule
    // drew snapped directions, so its turns stepped in lunar, where the
    // player selects it, and not in padtest, where nothing does).
    let step = std::f32::consts::TAU / 16.0;
    let mut engine = spawn_rover();
    let body = engine.names["rover"];
    engine.time.delta = 0.0;
    for k in 0..50 {
        let h_deg = k as f32 * 7.3;
        assert_eq!(engine.vehicle_face("rover", h_deg), 1);
        let mut states = Vec::new();
        for selected in [false, true] {
            if selected {
                engine.selection.selected.insert(body);
            } else {
                engine.selection.selected.remove(&body);
            }
            engine.update_vehicles();
            let h = engine.world.get::<&IsoVehicle>(body).unwrap().heading;
            assert!((wrap_pi(h - h_deg.to_radians())).abs() < 1e-4, "faced {h_deg}");
            let bp = pos(&engine, "rover");
            for (name, off) in ROVER_LAYERS {
                let e = engine.names[name];
                let p = engine.world.get::<&Transform>(e).unwrap().position;
                let t = chassis_to_tile(off, h);
                assert!(
                    (p.x - (bp.x + t[0])).abs() < 1e-4 && (p.y - (bp.y + t[1])).abs() < 1e-4,
                    "{name} at {h_deg} deg (selected {selected}): {p} vs body {bp} + {t:?}"
                );
                let b = engine.world.get::<&IsoSprite>(e).unwrap().dir_blend.expect("dir_interp");
                let (_, _, t) = classic_core::vehicle_def::heading_neighbours(h, 16);
                assert!((b.dtheta_a - t * step).abs() < 1e-4, "{name} at {h_deg}");
            }
            states.push(layer_states(&engine));
        }
        assert_eq!(states[0], states[1], "selected vs not at {h_deg} deg");
    }
}

#[test]
fn front_tyres_steer_into_the_turn_both_ways() {
    // `steer` is turn-left positive (the baked frames' sense); a positive
    // tile-space heading change is a right turn.
    let mut engine = spawn_rover();
    let body = engine.names["rover"];
    let wheel = |engine: &Engine| {
        let v = engine.world.get::<&IsoVehicle>(body).unwrap();
        (v.steer, v.reversing)
    };
    let steer_axis = rover_def().layers[2].steer.unwrap();
    // Forward, the goal ahead and to the right (South-East of an East-facing
    // rover): the tyres steer right.
    engine.world.get::<&mut IsoVehicle>(body).unwrap().path = vec![[12, 12], [16, 15]];
    engine.time.delta = 0.1;
    for _ in 0..2 {
        engine.update_vehicles();
    }
    let (steer, rev) = wheel(&engine);
    assert!(!rev && steer < -0.1, "forward right turn: steer {steer}");
    assert_eq!(steer_axis.index(steer), 0, "the full-right frame");
    // Backing round to a goal behind: the nose swings right (heading up) while
    // reversing, so the tyres steer left.
    assert!(engine.vehicle_teleport("rover", 12.0, 12.0));
    engine.world.get::<&mut IsoVehicle>(body).unwrap().path = vec![[12, 12], [5, 13]];
    let h0 = engine.world.get::<&IsoVehicle>(body).unwrap().heading;
    for _ in 0..3 {
        engine.update_vehicles();
    }
    let (steer, rev) = wheel(&engine);
    let h1 = engine.world.get::<&IsoVehicle>(body).unwrap().heading;
    assert!(rev && wrap_pi(h1 - h0) > 0.0, "reversing, nose swinging right");
    assert!(steer > 0.1, "reversing right swing: steer {steer}");
    assert_eq!(steer_axis.index(steer), 2, "the full-left frame");
}

#[test]
fn floor_rects_raise_each_wheel_at_their_edge() {
    // An East-facing rover at (12, 12): front contacts at x ≈ 13.69, rear at
    // x ≈ 10.04; left (north) at y ≈ 9.41, right at y ≈ 14.59.
    let mut engine = spawn_rover();
    let body = engine.names["rover"];
    let base = engine.height_at(12.0, 12.0);
    assert_eq!(base, engine.height_at(3.0, 20.0), "a flat test map");
    let teleport = |engine: &mut Engine| {
        engine.world.get::<&mut IsoVehicle>(body).unwrap().heading = 0.0;
        assert!(engine.vehicle_teleport("rover", 12.0, 12.0));
        engine.time.delta = 0.0;
        engine.update_vehicles();
        IsoVehicle::clone(&engine.world.get::<&IsoVehicle>(body).unwrap())
    };
    // The front wheels on a deck 0.3 m up, the rear on the terrain: each wheel
    // takes its own ground, the body pitches nose-up over the wheelbase and
    // sits at the mean of its contacts.
    assert!(engine.set_floor_rect(1, 20.0, 0.0, 13.0, 24.0, base + 0.3), "either corner order");
    let v = teleport(&mut engine);
    assert_eq!(
        v.wheel_h.map(|h| ((h - base) * 1e4).round() / 1e4),
        [0.3, 0.3, 0.0, 0.0],
        "fl fr on, rl rr off"
    );
    let wheelbase = 1.19 + 1.38;
    assert!((v.pitch - (0.3f32 / wheelbase).atan()).abs() < 1e-4, "pitch {}", v.pitch);
    assert!(v.roll.abs() < 1e-5);
    assert!((v.altitude - (base + 0.15)).abs() < 1e-5);
    // Drawn over the terrain, untouched by the floor: a layer's altitude is
    // its height above the terrain (the sprite model re-adds the terrain).
    for name in ["rover.wheel_fl", "rover.wheel_rl"] {
        let e = engine.names[name];
        let z = engine.world.get::<&Transform>(e).unwrap().position.z;
        let alt = engine.world.get::<&IsoSprite>(e).unwrap().frame_offset.z;
        assert!((alt - (z - base)).abs() < 1e-5, "{name}: altitude {alt} vs z {z}");
    }
    assert_eq!(engine.height_at(14.0, 12.0), base, "the terrain itself is unchanged");
    assert_eq!(engine.ground_at(14.0, 12.0), base + 0.3);
    assert_eq!(engine.ground_at(12.99, 12.0), base, "edges are sharp");
    // A deck under the left wheels only: the left side rides up, the body
    // rolls left-up.
    assert!(engine.clear_floor_rect(1));
    assert!(engine.set_floor_rect(2, 0.0, 0.0, 24.0, 12.0, base + 0.3));
    let v = teleport(&mut engine);
    assert_eq!(
        v.wheel_h.map(|h| ((h - base) * 1e4).round() / 1e4),
        [0.3, 0.0, 0.3, 0.0],
        "fl rl on, fr rr off"
    );
    assert!((v.roll - (0.3f32 / 3.64).atan()).abs() < 1e-4, "roll {}", v.roll);
    // A floor below the terrain changes nothing; clearing restores it.
    assert!(engine.set_floor_rect(3, 0.0, 0.0, 24.0, 24.0, base - 1.0));
    assert!(engine.clear_floor_rect(2));
    let v = teleport(&mut engine);
    assert_eq!(v.wheel_h, [base; 4]);
    assert!(engine.clear_floor_rect(3));
    assert!(!engine.clear_floor_rect(3), "already gone");
    assert!(!engine.set_floor_rect(4, f32::NAN, 0.0, 1.0, 1.0, 0.0));
    assert_eq!(teleport(&mut engine).pitch, 0.0);
}

/// The tank with a beacon spot and a lamp emitter declared on its def.
fn tank_with_def_lights() -> Engine {
    let mut engine = socket_tank();
    let def = engine.vehicles.get_mut("tank").unwrap();
    def.lights = serde_json::from_value(serde_json::json!([{
        "kind": "spot", "socket": "lamp", "position": [0.0, 0.0, 0.1], "color": [1, 0.5, 0],
        "intensity": 2.0, "radius": 5, "dir": [1.0, 0.0, -0.25], "cone_angle": 0.4
    }]))
    .unwrap();
    def.emitters = serde_json::from_value(serde_json::json!([{
        "effect": "glow", "socket": "muzzle"
    }]))
    .unwrap();
    classic_core::vehicle_def::validate(def).expect("sockets resolve");
    engine
}

#[test]
fn a_defs_lights_and_emitters_come_and_go_with_each_vehicle() {
    let mut engine = tank_with_def_lights();
    // the scene's tank predates the def's lights: spawn two more at runtime
    assert!(engine.spawn_vehicle("tank", "t1", 4.0, 4.0));
    assert!(engine.spawn_vehicle("tank", "t2", 16.0, 16.0));
    for name in ["t1", "t2"] {
        let light = engine.world.get::<&Light>(engine.names[&format!("{name}__light0")]).unwrap();
        assert_eq!((light.parent.as_deref(), light.node.as_deref()), (Some(name), Some("lamp")));
        let em = engine.world.get::<&Emitter>(engine.names[&format!("{name}__emitter0")]).unwrap();
        assert_eq!((em.parent.as_deref(), em.node.as_deref()), (Some(name), Some("muzzle")));
    }
    // each lamp sits on its own vehicle's socket, at full strength
    let lamps: Vec<_> = engine.gather_lights();
    assert_eq!(lamps.len(), 2);
    for (light, name) in lamps.iter().zip(["t1", "t2"]) {
        let at = engine.vehicle_socket_pos(name, "lamp").unwrap() + glam::Vec3::new(0.0, 0.0, 0.1);
        assert!(lamps.iter().any(|l| (l.position - at).length() < 1e-4), "{name}: {light:?}");
        assert_eq!(light.intensity, 2.0);
    }
    // a despawned vehicle takes its own, and only its own
    assert!(engine.despawn_named("t1"));
    assert!(!engine.names.contains_key("t1__light0") && !engine.names.contains_key("t1__emitter0"));
    assert!(engine.names.contains_key("t2__light0") && engine.names.contains_key("t2__emitter0"));
    assert_eq!(engine.gather_lights().len(), 1);
}

#[test]
fn socket_lamps_dim_with_the_vehicles_emissive_strength() {
    let mut engine = tank_with_def_lights();
    assert!(engine.spawn_vehicle("tank", "t1", 4.0, 4.0));
    let intensity = |engine: &Engine| engine.gather_lights()[0].intensity;
    assert_eq!(intensity(&engine), 2.0, "never set: authored");
    engine.vehicle_emissive("t1", 0.0);
    assert_eq!(intensity(&engine), 0.0, "emissive 0 puts the lamps out");
    engine.vehicle_emissive("t1", 0.5);
    assert_eq!(intensity(&engine), 1.0);
    engine.vehicle_emissive("t1", 1.8);
    assert_eq!(intensity(&engine), 2.0, "a bloom above 1 leaves them authored");
    // the emitter on a socket scales alike; anything off a socket does not
    assert_eq!(engine.vehicle_lamp_scale(Some("t1"), Some("muzzle")), 1.0);
    engine.vehicle_emissive("t1", 0.25);
    assert_eq!(engine.vehicle_lamp_scale(Some("t1"), Some("muzzle")), 0.25);
    assert_eq!(engine.vehicle_lamp_scale(Some("t1"), None), 1.0, "wheel dust is no lamp");
    assert_eq!(engine.vehicle_lamp_scale(Some("tilemap"), Some("x")), 1.0, "not a vehicle");
}

#[test]
fn a_def_light_on_an_unknown_socket_is_refused() {
    let mut def = tank_def();
    def.lights = serde_json::from_value(serde_json::json!([{
        "socket": "nope", "position": [0, 0, 0], "color": [1, 1, 1]
    }]))
    .unwrap();
    def.emitters = serde_json::from_value(serde_json::json!([{ "effect": "glow" }])).unwrap();
    let errs = classic_core::vehicle_def::validate(&def).unwrap_err();
    assert!(errs.iter().any(|e| e.contains("light 0: unknown socket 'nope'")), "{errs:?}");
    assert!(errs.iter().any(|e| e.contains("emitter 0: needs a `socket`")), "{errs:?}");
}

/// A sheet entry with an anchor-relative depth companion (`global`: a
/// legacy whole-window one instead).
fn depth_sheet(global: bool) -> classic_core::types::SpriteSheetEntry {
    serde_json::from_value(serde_json::json!({
        "name": "s", "src": "/res/s.png", "size": [64, 64], "depth": "/res/s_depth.png",
        "depth_mode": if global { "global" } else { "anchor" }, "depth_range_m": 1.0
    }))
    .unwrap()
}

/// The tilting tank on the ~8° slope with a tilt-warping hull, its crate
/// either baked on pitch / roll axes (`tilt_interp`) or flat (no axes, a
/// `dir_interp` anchor-depth sheet), and the turret's crane flat.
fn tank_with_flat_riders(crate_axes: bool) -> Engine {
    let mut engine = spawn_tilting_tank_on_slope(0.1);
    let def = engine.vehicles.get_mut("tank").unwrap();
    if !crate_axes {
        let c = def.layers.iter_mut().find(|l| l.name == "crate").unwrap();
        (c.pitch, c.roll) = (None, None);
    }
    for (t, tilt) in
        [("tankHull", true), ("tankCrate", crate_axes), ("tankCrane", false), ("tankTurret", false)]
    {
        let table = engine.frame_tables.get_mut(t).unwrap();
        table.dir_interp = true;
        table.tilt_interp = tilt;
        table.sheets = vec![depth_sheet(false)];
    }
    engine
}

fn blend(engine: &Engine, entity: &str) -> classic_core::components::DirBlend {
    engine.world.get::<&IsoSprite>(engine.names[entity]).unwrap().dir_blend.expect("blends")
}

/// The bake pose of a frame (yaw after the body tilt), as the kit renders.
fn bake_pose(heading: f32, pitch: f32, roll: f32) -> glam::Quat {
    glam::Quat::from_rotation_z(-heading) * classic_core::vehicle_def::tilt_rotation(pitch, roll)
}

/// `sheet.frag`'s `residual(p, phi)`.
fn shader_residual(tilt: [f32; 3], p: glam::Vec3, phi: f32) -> glam::Vec3 {
    let v = glam::Quat::from_rotation_z(phi) * p;
    let u = glam::Vec3::from(tilt);
    let w = (1.0 - u.dot(u)).max(0.0).sqrt();
    v + 2.0 * u.cross(u.cross(v) + w * v)
}

#[test]
fn an_untilted_riding_layer_warps_its_level_frame_to_the_hull_tilt() {
    use classic_core::vehicle_def::{heading_neighbours, tilt_for_yaw};
    let mut engine = tank_with_flat_riders(false);
    let slope = (0.1 / TILE_M).atan();
    let pts = [glam::Vec3::new(0.6, -0.3, 1.1), glam::Vec3::new(-0.4, 0.5, 0.2)];
    let step = std::f32::consts::TAU / 16.0;
    for dir in [0, 3, 4, 9] {
        face(&mut engine, dir);
        let v = IsoVehicle::clone(&engine.world.get::<&IsoVehicle>(engine.names["tank"]).unwrap());
        let heading = v.heading;
        // the hull warps to the exact chassis tilt: what the riders lean by
        let hull = (v.pitch, v.roll);
        assert!(hull.0.hypot(hull.1) > slope * 0.9, "dir {dir}: on the slope {hull:?}");
        for (entity, yaw) in [("tank.crate", 0.0), ("tank.crane", 0.0)] {
            // the level frame (no tilt axes), warped by the full residual
            let b = blend(&engine, entity);
            assert!(b.third.is_none(), "{entity}: no other tilt level to take a third from");
            let (p, r) = tilt_for_yaw(hull.0, hull.1, yaw);
            let h = heading + yaw;
            let (a, bb, _) = heading_neighbours(h, 16);
            for (d, tilt) in [(a, b.tilt), (bb, b.tilt)] {
                let src = d as f32 * step;
                let want = bake_pose(h, p, r) * bake_pose(src, 0.0, 0.0).inverse();
                for pt in pts {
                    let got = shader_residual(tilt, pt, -(h - src));
                    assert!(
                        (got - want * pt).length() < 1e-4,
                        "dir {dir} {entity} from {d}: {got} vs {}",
                        want * pt
                    );
                }
            }
        }
    }
}

#[test]
fn a_flat_rider_matches_a_tilted_one_in_frame_offset_and_pose() {
    use classic_core::vehicle_def::tilt_rotation;
    // the same crate on the same slope, baked on 5 × 3 tilt levels or flat
    let mut tilted = tank_with_flat_riders(true);
    let mut flat = tank_with_flat_riders(false);
    for dir in [0, 4, 6, 11] {
        face(&mut tilted, dir);
        face(&mut flat, dir);
        // the same placement (the offset rides the full body tilt either way)
        assert!((pos(&tilted, "tank.crate") - pos(&flat, "tank.crate")).length() < 1e-6);
        let alt =
            |e: &Engine| e.world.get::<&IsoSprite>(e.names["tank.crate"]).unwrap().frame_offset.z;
        assert!((alt(&tilted) - alt(&flat)).abs() < 1e-6);
        // the flat one draws its level frame; the tilted one its nearest level
        let frame =
            |e: &Engine| e.world.get::<&IsoSprite>(e.names["tank.crate"]).unwrap().frame as u32;
        assert_eq!(frame(&flat) % 16, frame(&tilted) % 16, "the same direction");
        assert!(frame(&flat) < 16, "the level (only) frame");
        // ... and both end on the same drawn pose: level ∘ residual
        let v = IsoVehicle::clone(&flat.world.get::<&IsoVehicle>(flat.names["tank"]).unwrap());
        let ax = classic_core::vehicle_def::AngleAxis::symmetric(5, 20.0);
        let rx = classic_core::vehicle_def::AngleAxis::symmetric(3, 20.0);
        let lvl = (ax.angle(ax.index(v.pitch)), rx.angle(rx.index(v.roll)));
        let pose = |tilt: [f32; 3], level: (f32, f32)| {
            let u = glam::Vec3::from(tilt);
            let w = (1.0 - u.dot(u)).max(0.0).sqrt();
            glam::Quat::from_xyzw(u.x, u.y, u.z, w)
                * glam::Quat::from_rotation_z(-v.heading)
                * tilt_rotation(level.0, level.1)
        };
        let (a, b) = (
            pose(blend(&tilted, "tank.crate").tilt, lvl),
            pose(blend(&flat, "tank.crate").tilt, (0.0, 0.0)),
        );
        assert!(1.0 - a.dot(b).abs() < 1e-6, "dir {dir}: {a} vs {b}");
    }
}

#[test]
fn the_flat_tilt_warp_needs_an_anchor_depth_sheet_and_respects_the_opt_out() {
    use super::layers::flat_tilt_warp;
    let def = tank_def();
    let crane = def.layers.iter().find(|l| l.name == "crane").unwrap().clone();
    let mut table = FrameTable {
        version: 2,
        sheets: vec![depth_sheet(false)],
        frames: Default::default(),
        dir_interp: true,
        axes: None,
        tilt_interp: false,
        companions: vec![],
    };
    assert!(flat_tilt_warp(&crane, &table));
    let mut off = crane.clone();
    off.tilt_warp = false;
    assert!(!flat_tilt_warp(&off, &table), "opted out");
    let json = serde_json::to_value(&off).unwrap();
    assert_eq!(json["tilt_warp"], false, "the opt-out round-trips");
    assert!(serde_json::to_value(&crane).unwrap().get("tilt_warp").is_none(), "on: omitted");
    let mut axes = crane.clone();
    axes.pitch = Some(classic_core::vehicle_def::AngleAxis::symmetric(3, 20.0));
    assert!(!flat_tilt_warp(&axes, &table), "a baked axis warps by `tilt_interp`");
    table.sheets = vec![depth_sheet(false), depth_sheet(true)];
    assert!(!flat_tilt_warp(&crane, &table), "a global-depth sheet cannot lift texels");
    table.sheets = vec![depth_sheet(false)];
    table.dir_interp = false;
    assert!(!flat_tilt_warp(&crane, &table), "no direction warp, no tilt warp");
    // opted out on the slope: the crane stays level (no residual)
    let mut engine = tank_with_flat_riders(false);
    let tank = engine.vehicles.get_mut("tank").unwrap();
    tank.layers.iter_mut().find(|l| l.name == "crane").unwrap().tilt_warp = false;
    face(&mut engine, 0);
    assert_eq!(blend(&engine, "tank.crane").tilt, [0.0; 3]);
    assert!(blend(&engine, "tank.crate").tilt.iter().any(|v| v.abs() > 1e-3));
}

/// The rover (a `tilt_interp` hull) on a ramp of `deg` degrees rising
/// toward East, facing tile heading `dir` of 16, left to settle.
fn rover_on_ramp(deg: f32, dir: u32, hull_tilt_interp: bool) -> Engine {
    let mut engine = spawn_rover();
    engine.frame_tables.get_mut("roverHull").unwrap().tilt_interp = hull_tilt_interp;
    let rise = deg.to_radians().tan() * TILE_M;
    let tm = engine.names["tilemap"];
    engine.world.get::<&mut classic_core::components::Tilemap>(tm).unwrap().height_data =
        (0..25 * 25).map(|i| (i % 25) as f32 * rise).collect();
    engine.world.get::<&mut IsoVehicle>(engine.names["rover"]).unwrap().direction = dir;
    assert!(engine.vehicle_teleport("rover", 12.0, 12.0));
    for _ in 0..90 {
        engine.time.delta = 1.0 / 30.0;
        engine.update_vehicles();
    }
    engine
}

#[test]
fn a_tilt_interp_hull_leans_to_the_terrain_itself() {
    // 0..20° ramps, uphill (pitch) and across (roll): the chassis and the
    // hull's drawn tilt both read the slope within 1° (no dead zone)
    for deg in [0.0f32, 3.0, 7.0, 10.0, 13.7, 17.0, 20.0] {
        for (dir, pitch_axis) in [(0, true), (4, false), (8, true), (12, false)] {
            let engine = rover_on_ramp(deg, dir, true);
            let v =
                IsoVehicle::clone(&engine.world.get::<&IsoVehicle>(engine.names["rover"]).unwrap());
            // East uphill: facing East pitches up, West down; facing South
            // East is the left side (left-up roll), North the right
            let sign = if dir == 0 || dir == 4 { 1.0 } else { -1.0 };
            let (along, across) = if pitch_axis { (v.pitch, v.roll) } else { (v.roll, v.pitch) };
            let err = (along.to_degrees() - sign * deg).abs();
            assert!(err < 1.0, "{deg}° dir {dir}: {:.2}° along", along.to_degrees());
            assert!(across.to_degrees().abs() < 1.0, "{deg}° dir {dir}: {across} across");
            // the hull draws it: residual from its nearest level to the slope
            let def = engine.vehicles["rover"].clone();
            let hull = def.layers.iter().find(|l| l.kind == LayerKind::Hull).unwrap();
            let pick = classic_core::vehicle_def::pick_tilt(
                hull.pitch, hull.roll, v.heading, v.pitch, v.roll, true,
            );
            let drawn = if pitch_axis { pick.drawn.0 } else { pick.drawn.1 };
            assert!((drawn.to_degrees() - sign * deg).abs() < 1.0, "{deg}° dir {dir}: drawn");
            let blend =
                engine.world.get::<&IsoSprite>(engine.names["rover"]).unwrap().dir_blend.unwrap();
            assert!(
                blend.tilt.iter().zip(pick.residual).all(|(a, b)| (a - b).abs() < 1e-5),
                "{deg}° dir {dir}: the hull warps to the chassis tilt"
            );
        }
    }
}

#[test]
fn a_hull_drawn_from_its_levels_keeps_the_dead_zone() {
    // no `tilt_interp`: half a 20° step (10°) of the slope is absorbed
    let engine = rover_on_ramp(13.7, 0, false);
    let v = IsoVehicle::clone(&engine.world.get::<&IsoVehicle>(engine.names["rover"]).unwrap());
    assert!((v.pitch.to_degrees() - 3.7).abs() < 0.5, "{}", v.pitch.to_degrees());
}

/// A def that fails validation is still registered (`register_manifest_metadata`
/// only warns), so the per-frame framing has to survive its arithmetic.
#[test]
fn a_registered_def_with_overflowing_frames_never_panics() {
    let mut def = tank_def();
    def.layers[3].fire_frames = 70_000;
    def.layers[3].spin_frames = 70_000;
    def.layers[4].clips.insert("swing".into(), ClipDef { start: u32::MAX, frames: 2, fps: 10.0 });
    let errs = def.validate().unwrap_err().join("\n");
    assert!(errs.contains("layer 'turret': frame count overflows"), "{errs}");
    assert!(errs.contains("clip 'swing' start 4294967295 + frames 2 overflows"), "{errs}");

    let mut engine = Engine::new_for_test();
    let tm =
        engine.world.spawn((super::tests::flat_tilemap_pub(24, 24), Role::new(RoleKind::Tilemap)));
    engine.names.insert("tilemap".into(), tm);
    engine.vehicles.insert("tank".into(), def);
    tables(&mut engine);
    assert!(engine.spawn_vehicle("tank", "tank", 8.0, 8.0));
    assert!(engine.vehicle_play("tank", "crane", "swing", 1.0, 0));
    assert!(engine.vehicle_play("tank", "turret", super::FIRE_CLIP, 1.0, 0));
    assert!(engine.vehicle_aim_angles("tank", 135.0, 25.0));
    for _ in 0..8 {
        engine.time.delta = 0.15;
        engine.update_vehicles();
    }
    // the second clip frame is past `u32::MAX`: an index no sheet holds
    assert_eq!(frame_name(&engine, "tank.crane"), format!("tankCrane_{}", u32::MAX));
    let cd = ClipDef { start: u32::MAX, frames: 2, fps: 10.0 };
    let play = ClipPlay { clip: "swing".into(), time: 0.15, speed: 1.0, repeat: 0 };
    assert_eq!(clip_frame(&cd, &play), (u32::MAX, false));
}

fn census(e: &Engine) -> (u32, usize, usize) {
    (e.world.len(), e.names.len(), e.name_order.len())
}

#[test]
fn despawning_a_v2_vehicle_takes_its_layers_and_frees_its_name() {
    let mut engine = spawn_tank(8.0, 8.0);
    assert!(engine.spawn_vehicle("tank", "t2", 12.0, 12.0));
    let both = census(&engine);
    for round in 0..3 {
        let parts = engine.vehicle_part_entities("tank");
        assert_eq!(parts.len(), 6, "the hull and its five layers");
        assert!(engine.despawn_named("tank"));
        assert!(parts.iter().all(|&e| !engine.world.contains(e)), "a layer is still alive");
        let left: Vec<_> = engine
            .names
            .keys()
            .chain(&engine.name_order)
            .filter(|n| n.as_str() == "tank" || n.starts_with("tank."))
            .collect();
        assert!(left.is_empty(), "names left registered: {left:?}");
        // the other tank keeps every part of its own
        assert_eq!(engine.vehicle_part_entities("t2").len(), 6);
        assert!(engine.spawn_vehicle("tank", "tank", 8.0, 8.0), "round {round}: the name is free");
        assert_eq!(census(&engine), both, "round {round}");
        engine.update_vehicles();
    }
}

#[test]
fn a_v2_spawn_that_collides_part_way_leaves_nothing_behind() {
    let mut engine = spawn_tank(8.0, 8.0);
    // Someone else holds the fourth layer's name: the tracks spawn first.
    assert!(engine.spawn_named("t2.turret"));
    let before = census(&engine);
    assert!(!engine.spawn_vehicle("tank", "t2", 12.0, 12.0));
    assert_eq!(census(&engine), before, "the tracks spawned before the collision were left");
    assert!(engine.names.contains_key("t2.turret"), "the colliding entity is not the spawn's");
    assert!(!engine.names.keys().any(|n| n.as_str() == "t2" || n.starts_with("t2.track")));
    // With the name free the same spawn goes through.
    assert!(engine.despawn_named("t2.turret"));
    assert!(engine.spawn_vehicle("tank", "t2", 12.0, 12.0));
    assert_eq!(engine.vehicle_part_entities("t2").len(), 6);

    // A def whose own layers collide (it fails validation, yet registers).
    let mut twin = tank_def();
    twin.layers[2].name = "track_l".into();
    engine.vehicles.insert("twin".into(), twin);
    let before = census(&engine);
    assert!(!engine.spawn_vehicle("twin", "t3", 4.0, 4.0));
    assert_eq!(census(&engine), before);
}
