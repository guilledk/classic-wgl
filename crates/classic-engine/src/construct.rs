//! `Engine` construction: `Engine::new` (every field's initial value),
//! `Engine::new_for_test` and `Default`.  Split out of `lifecycle.rs`.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

use classic_core::collision::PhysicsProvider;
use classic_core::pathfinder;
use classic_core::tilemap::TILE_M;
use classic_core::Camera;
use classic_platform::InputState;
use glam::Vec3;

use crate::{fields, inventory_ui, light, particles, selection, Engine, Time};

impl Engine {
    /// Create an Engine without a GL context — useful for testing non-rendering
    /// subsystems (UI layout, collision dispatch, tilemap math, etc.).
    pub fn new_for_test() -> Self {
        Self::new()
    }

    pub fn new() -> Self {
        // Component registry is a global RwLock<HashMap>. Tests that share
        // it must use --test-threads=1. spawn/load order determines entity
        // IDs, which affects golden trace stability.
        classic_core::register_all_components();
        classic_core::instrument::init_from_env();
        Self {
            gfx: None,
            gfx_full: false,
            world_hidden: false,
            world: hecs::World::new(),
            camera: Camera::new(Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0)),
            time: Time::default(),
            names: HashMap::new(),
            name_order: Vec::new(),
            namespace: String::new(),
            physics: PhysicsProvider::new(),
            collider_names: HashMap::new(),
            collider_pids: HashMap::new(),
            selectable_colliders: HashSet::new(),
            subscribed: HashSet::new(),
            guest_events: VecDeque::new(),
            guest_hover: None,
            // RTS selection is on unless something turns it off (the dev
            // editor while a terrain-paint tool owns the drag): it used to
            // start off and only the dev HUD's update closure turned it on,
            // so a game without the dev layer (`CLASSIC_NO_UI`, or no
            // `host_features`) selected nothing.
            guest_flags: HashMap::from([("rts_selection".to_string(), true)]),
            scroll_speed: 600.0,
            input: InputState::new(),
            scripted_input: Default::default(),
            show_grid: false,
            light_ambient: [0.15, 0.15, 0.2],
            light_dir: [0.566_422, -0.070_803, 0.821_068],
            light_color: [1.0, 0.95, 0.85],
            light_handles: light::LightHandles::new(),
            particles: particles::ParticleSystem::default(),
            emitter_handles: particles::EmitterHandles::new(),
            animations: HashMap::new(),
            sdf_fonts: HashMap::new(),
            frame_tables: HashMap::new(),
            texture_depths: HashMap::new(),
            texture_normals: HashMap::new(),
            texture_names: HashSet::new(),
            vehicles: HashMap::new(),
            vehicle_anchors: HashMap::new(),
            models: HashMap::new(),
            model_generation: 0,
            pose_scratch: Default::default(),
            node_index: Default::default(),
            model_gpu: Default::default(),
            model_textures: HashMap::new(),
            items: classic_core::inventory::ItemRegistry::default(),
            next_ghost_group: 1,
            rom_manifest_json: None,
            rom_manifest: None,
            rom_resources: None,
            loaded_roms: Vec::new(),
            ui: None,
            selection: selection::SelectionSet::default(),
            rts_box: None,
            selection_mode: -1,
            selection_begin_screen: glam::Vec3::new(-1.0, -1.0, -1.0),
            base_height_scale: 32.0,
            nav_slope_threshold: 2.0,
            nav_snapshot: Arc::new(pathfinder::NavSnapshot::new(0, 0, Vec::new())),
            nav_version: 0,
            synchronous_workers: false,
            next_path_id: 1,
            pathfinder: None,
            vehicle_nav_snapshot: Arc::new(pathfinder::VehicleNavSnapshot::new(
                0,
                0,
                Vec::new(),
                Vec::new(),
                TILE_M,
            )),
            vehicle_path_entities: HashMap::new(),
            preview_paths: HashMap::new(),
            floor_rects: Default::default(),
            vehicle_blocks: Default::default(),
            vehicle_block_owners: Default::default(),
            vehicle_replans: Vec::new(),
            vehicle_follow_guard: true,
            vehicle_pose_goals: HashMap::new(),
            vehicle_goto_requests: HashMap::new(),
            vehicle_goto_latest: HashMap::new(),
            vehicle_blocks_gen: 0,
            preview_probe: None,
            next_task_id: 0,
            guest_worker: None,
            fields: fields::FieldRegistry::default(),
            inventory_ui: inventory_ui::InventoryUi::default(),
            nav_gpu: None,
            debug_frame: 0,
            pre_update_hooks: Vec::new(),
            selection_end_hooks: Vec::new(),
            overlay_hooks: Vec::new(),
            test_runner: None,
            bench: Default::default(),
            test_should_close: false,
            test_failed: false,
            golden_capture_frame: 55, // default: one frame after default scenario's last step (54)
            update_fns: Vec::new(),
            sim_paused: false,
            trace: None,
            tilemap_gpu: HashMap::new(),
            sdf_text_gpu: HashMap::new(),
            graphs: Default::default(),
            last_vw: 0.0,
            last_vh: 0.0,
            pixel_ratio: 1.0,
            last_pixel_ratio: 0.0,
        }
    }
}

impl Default for Engine {
    fn default() -> Self {
        Self::new()
    }
}
