//! Vehicle blocks: tile rects only vehicles may not drive over
//! (`set_vehicle_block`), a layer of its own beside the nav grid.  The nav
//! grid encodes human walkability (slope-limited), which the vehicle search
//! ignores (a vehicle derives its own slope limits), so a structure flush
//! with the ground (a crane's rails) has no way onto the vehicle search but
//! a `blocks_nav` collider.  The vehicle search's blocking grid is the
//! `blocks_nav` colliders' footprints and these rects; human and `IsoAgent`
//! pathing never see them.
//!
//! Rects come in named sets, one id per structure (a building's ~90 rects in
//! one call), so clearing one structure never reopens cells another still
//! covers.  A change re-shares the vehicle snapshot with the pathfinder
//! worker (native and web) and stops every vehicle whose remaining route it
//! cuts, re-planning that vehicle to the same goal.
//!
//! A block with an owner (`set_vehicle_block_owner`) is open to that
//! vehicle only.  The shared snapshot leaves owned blocks out, and every
//! vehicle query carries the rects of the blocks *other* vehicles own
//! (`closed`), which the worker stamps on its per-search walkable grid: no
//! request copies or re-sends a grid, whoever owns what.

use classic_core::components::IsoVehicle;

use super::kinematics::search_footprint;
use super::{VehicleGotoPoll, VehicleGotoSubmit};
use crate::Engine;

/// Zero every cell of `grid` (`size_x × size_y`) under the rects of
/// `blocks` (inclusive tile rects, clipped to the grid).
pub(crate) fn stamp_vehicle_blocks<'a>(
    grid: &mut [i32],
    size_x: i32,
    size_y: i32,
    blocks: impl Iterator<Item = &'a [i32; 4]>,
) {
    for &[x0, y0, x1, y1] in blocks {
        let (x0, x1) = (x0.max(0), x1.min(size_x - 1));
        let (y0, y1) = (y0.max(0), y1.min(size_y - 1));
        for y in y0..=y1 {
            for x in x0..=x1 {
                grid[(y * size_x + x) as usize] = 0;
            }
        }
    }
}

impl Engine {
    /// Set (or replace) vehicle block `id`: the inclusive tile rects
    /// `[x0, y0, x1, y1]` (either corner order) vehicles may not drive over.
    /// An empty list clears it.  Re-plans the vehicles whose routes it cuts.
    pub fn set_vehicle_block(&mut self, id: i32, rects: &[[i32; 4]]) {
        let rects: Vec<[i32; 4]> = rects
            .iter()
            .map(|&[x0, y0, x1, y1]| [x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)])
            .collect();
        if rects.is_empty() {
            self.clear_vehicle_block(id);
            return;
        }
        if self.vehicle_blocks.get(&id) == Some(&rects) {
            return;
        }
        self.vehicle_blocks.insert(id, rects);
        self.vehicle_blocks_changed();
    }

    /// Give vehicle block `id` an owner: vehicle `owner`'s own searches drive
    /// through it while every other vehicle's respect it (a lane reserved
    /// for the vehicle working in it); `None` makes it block everyone again.
    /// The block keeps its owner when its rects are replaced, and loses it
    /// when cleared.  Re-plans the routes the change cuts (the old owner's
    /// through it).  `false` when there is no block `id`.
    pub fn set_vehicle_block_owner(&mut self, id: i32, owner: Option<&str>) -> bool {
        if !self.vehicle_blocks.contains_key(&id) {
            return false;
        }
        let owner = owner.filter(|o| !o.is_empty()).map(str::to_string);
        if self.vehicle_block_owners.get(&id) == owner.as_ref() {
            return true;
        }
        match owner {
            Some(o) => self.vehicle_block_owners.insert(id, o),
            None => self.vehicle_block_owners.remove(&id),
        };
        // an owned block leaves the shared grid (an unowned one joins it)
        self.vehicle_blocks_changed();
        true
    }

    /// The rects of the vehicle blocks other vehicles than `vehicle` own:
    /// closed to it on top of the shared grid ([`crate::hooks::BlockView`]).
    pub(crate) fn closed_vehicle_blocks(&self, vehicle: &str) -> Vec<[i32; 4]> {
        self.vehicle_block_owners
            .iter()
            .filter(|(_, owner)| owner.as_str() != vehicle)
            .filter_map(|(id, _)| self.vehicle_blocks.get(id))
            .flatten()
            .copied()
            .collect()
    }

    /// Remove vehicle block `id`; `false` when there is none.
    pub fn clear_vehicle_block(&mut self, id: i32) -> bool {
        self.vehicle_block_owners.remove(&id);
        let had = self.vehicle_blocks.remove(&id).is_some();
        if had {
            self.vehicle_blocks_changed();
        }
        had
    }

    /// Re-share the vehicle snapshot and re-plan the routes the change cut.
    /// The humanoid nav grid never sees vehicle blocks, so it is left alone.
    fn vehicle_blocks_changed(&mut self) {
        self.vehicle_blocks_gen += 1;
        let obstacles = self.compute_nav_obstacles();
        self.share_vehicle_nav_snapshot(&obstacles);
        self.replan_cut_vehicle_routes();
    }

    /// Whether `route` (from where the vehicle stands; a pose route with its
    /// segments' `gears`) is clear on `vehicle`'s vehicle blocking grid as it
    /// is now: the shared one, with the blocks other vehicles own closed on
    /// top (copied only then).  Clear when there is no grid to check on.
    fn route_clear_for(
        &self,
        vehicle: &str,
        footprint: &classic_core::pathfinder::VehicleFootprint,
        route: &[(i32, i32)],
        gears: Option<&[bool]>,
    ) -> bool {
        let snap = &self.vehicle_nav_snapshot;
        let (sx, sy) = (snap.size_x, snap.size_y);
        if snap.structural.len() != (sx * sy) as usize {
            return true;
        }
        let closed = self.closed_vehicle_blocks(vehicle);
        let view = (!closed.is_empty()).then(|| {
            let mut grid = snap.structural.clone();
            classic_core::pathfinder::stamp_rects(&mut grid, sx, sy, &closed);
            grid
        });
        let grid = view.as_deref().unwrap_or(snap.structural.as_slice());
        match gears {
            // a pose route is checked along the chords it drives, in gear
            Some(gears) => {
                classic_core::pathfinder::route_clear_pose(grid, sx, sy, route, gears, footprint)
            }
            None => classic_core::pathfinder::route_clear(grid, sx, sy, route, footprint),
        }
    }

    /// Whether a route just searched for vehicle `ve` (not installed yet;
    /// `gears` for a pose route) is clear on its blocking grid as it is now:
    /// [`Engine::vehicle_goto_poll`]'s check of a route requested before a
    /// vehicle block change.
    pub(crate) fn vehicle_route_clear(
        &self,
        ve: hecs::Entity,
        path: &[[i32; 2]],
        gears: Option<&[bool]>,
    ) -> bool {
        let Ok(v) = self.world.get::<&IsoVehicle>(ve) else { return true };
        let route: Vec<(i32, i32)> = path.iter().map(|c| (c[0], c[1])).collect();
        self.route_clear_for(&self.debug_name(ve), &search_footprint(&v), &route, gears)
    }

    /// Stop every vehicle whose remaining route (from the waypoint it left)
    /// is no longer clear on its vehicle blocking grid (the shared one, with
    /// the blocks other vehicles own closed on top), and submit a fresh
    /// search to its goal, polled by [`Engine::poll_vehicle_replans`].  An
    /// airborne vehicle (which takes no goto) just stops, and so does one
    /// with a newer route request in flight: that request is its goal now,
    /// and its route is checked when it arrives.
    fn replan_cut_vehicle_routes(&mut self) {
        let cut: Vec<(hecs::Entity, (i32, i32), Option<f32>)> = self
            .world
            .query::<&IsoVehicle>()
            .iter()
            .filter_map(|(e, v)| {
                if v.path_idx >= v.path.len() {
                    return None;
                }
                let from = v.path_idx.saturating_sub(1);
                let route: Vec<(i32, i32)> = v.path[from..].iter().map(|c| (c[0], c[1])).collect();
                let pose = v.path_reverse.len() == v.path.len();
                let clear = self.route_clear_for(
                    &self.debug_name(e),
                    &search_footprint(v),
                    &route,
                    pose.then(|| &v.path_reverse[from..]),
                );
                let goal = *route.last()?;
                (!clear).then_some((e, goal, v.goal_heading.filter(|_| pose)))
            })
            .collect();
        for (ve, goal, heading) in cut {
            if let Ok(mut v) = self.world.get::<&mut IsoVehicle>(ve) {
                v.path.clear();
                v.path_idx = 0;
                v.path_reverse.clear();
                v.goal_heading = None;
            }
            let name = self.debug_name(ve);
            if self.vehicle_goto_latest.contains_key(&ve) {
                classic_core::cl_info!(
                    classic_core::instrument::Chan::Path,
                    "vehicle block cut {name}'s route: a newer request is in flight"
                );
                continue;
            }
            classic_core::cl_info!(
                classic_core::instrument::Chan::Path,
                "vehicle block cut {name}'s route: re-planning to {goal:?}"
            );
            let submit = match heading {
                Some(h) => self.vehicle_goto_pose(
                    &name,
                    goal.0 as f32 + 0.5,
                    goal.1 as f32 + 0.5,
                    h.to_degrees(),
                ),
                None => self.vehicle_goto(&name, goal.0, goal.1),
            };
            if let VehicleGotoSubmit::Submitted(id) = submit {
                self.vehicle_replans.push(id);
            }
        }
    }

    /// Have `update_vehicles` poll vehicle route request `id` and install its
    /// route when it resolves (as the vehicle-block re-plans are), for a host
    /// that submits a route without polling it itself (a test scenario).
    pub fn vehicle_goto_autopoll(&mut self, id: u64) {
        self.vehicle_replans.push(id);
    }

    /// Poll the re-plans [`Engine::set_vehicle_block`] submitted: an
    /// accepted route is installed (by `vehicle_goto_poll`), a refused one
    /// leaves the vehicle stopped.  Runs at the top of `update_vehicles`.
    pub(crate) fn poll_vehicle_replans(&mut self) {
        let ids = std::mem::take(&mut self.vehicle_replans);
        for id in ids {
            if matches!(self.vehicle_goto_poll(id), VehicleGotoPoll::Pending) {
                self.vehicle_replans.push(id);
            }
        }
    }
}
